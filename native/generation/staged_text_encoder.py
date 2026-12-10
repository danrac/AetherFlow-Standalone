"""Private, exact-forward Qwen3 text-encoder block staging candidate.

The model's own forward remains in control of masks, RoPE, KV cache, hidden
state recording, and layer order. This wrapper only materializes one existing
decoder layer for its existing forward call, then returns it to meta storage.
"""
from __future__ import annotations

from collections.abc import Iterator, Mapping
from typing import Any, Callable

from lazy_safetensors import compatible_device, evict_module_to_meta, stream_state_dict_to_device
from staged_components import evict_component, initialize_supported_buffers


class _TensorSelectionView(Mapping[str, Any]):
    """Narrow immutable-key view used to load one owner from the open tensor map."""

    def __init__(self, source: Mapping[str, Any], *, include: Callable[[str], bool],
                 prefix: str = ""):
        self._source = source
        self._prefix = prefix
        self._keys = tuple(key[len(prefix):] for key in source
                           if key.startswith(prefix) and include(key))
        self._device = source._device
        if not self._keys or len(set(self._keys)) != len(self._keys):
            raise ValueError("text encoder tensor selection is empty or ambiguous")

    def __getitem__(self, key: str):
        if key not in self._keys:
            raise KeyError(key)
        return self._source[self._prefix + key]

    def __iter__(self) -> Iterator[str]:
        return iter(self._keys)

    def __len__(self) -> int:
        return len(self._keys)


class StreamedQwen3TextEncoder:
    """Stream exact Qwen3 decoder layers under the unchanged upstream forward."""

    def __init__(self, encoder, *, device: str, cancelled=lambda: False,
                 on_event=lambda *_args, **_kwargs: None,
                 runtime_memory_check=lambda _phase, **_projection: None,
                 runtime_text_projection: Mapping[str, Any] | None = None,
                 expected_layer_count: int | None = None):
        if not device or device == "meta":
            raise ValueError("a concrete text-encoder staging device is required")
        if encoder.training:
            raise ValueError("streamed Qwen3 text encoder must be in evaluation mode")
        if bool(getattr(encoder, "gradient_checkpointing", False)):
            raise ValueError("gradient checkpointing is unsupported for streamed text inference")
        config = getattr(encoder, "config", None)
        if getattr(config, "model_type", None) != "qwen3":
            raise ValueError("streamed text encoder supports only the pinned Qwen3 model type")
        layers = getattr(encoder, "layers", None)
        layer_count = getattr(config, "num_hidden_layers", None)
        if (layers is None or type(layer_count) is not int or layer_count < 1
                or len(layers) != layer_count
                or (expected_layer_count is not None and layer_count != expected_layer_count)):
            raise ValueError("Qwen3 layer list does not match its checked configuration")

        self.encoder = encoder
        self.device = device
        self.cancelled = cancelled
        self.on_event = on_event
        self.runtime_memory_check = runtime_memory_check
        self.runtime_text_projection = self._validate_runtime_projection(
            runtime_text_projection, layer_count) if runtime_text_projection is not None else None
        self.layer_count = layer_count
        self._source: Mapping[str, Any] | None = None
        self._resident_loaded = False
        self._installed = False
        self._active: tuple[int, Any] | None = None
        self._original_forwards: set[int] = set()
        self._validate_owner_aliases()
        if any("forward" in layer.__dict__ for layer in layers):
            raise ValueError("Qwen3 decoder layer already has an instance forward override")

    def _owner_for_name(self, name: str) -> str:
        parts = name.split(".", 2)
        if len(parts) == 3 and parts[0] == "layers" and parts[1].isdigit():
            return f"layers.{int(parts[1])}"
        return "resident"

    @staticmethod
    def _validate_runtime_projection(value: Mapping[str, Any], layer_count: int) -> dict:
        expected = {f"layers.{index}" for index in range(layer_count)}
        layers = value.get("layers") if isinstance(value, Mapping) else None
        if not isinstance(layers, Mapping) or set(layers) != expected:
            raise ValueError("runtime text projection does not match the configured Qwen3 layers")

        def nonnegative_int(mapping, key):
            item = mapping.get(key)
            if type(item) is not int or item < 0:
                raise ValueError(f"runtime text projection has invalid {key}")
            return item

        resident = {key: nonnegative_int(value, key) for key in (
            "resident_target_bytes", "resident_largest_source_bytes",
            "resident_largest_target_bytes")}
        resident["layers"] = {}
        for name in sorted(expected, key=lambda item: int(item.split(".")[1])):
            block = layers[name]
            resident["layers"][name] = {key: nonnegative_int(block, key) for key in (
                "target_bytes", "largest_source_bytes", "largest_target_bytes")}
        return resident

    def _validate_owner_aliases(self) -> None:
        for kind, iterator in (
            ("parameter", self.encoder.named_parameters(remove_duplicate=False)),
            ("buffer", self.encoder.named_buffers(remove_duplicate=False)),
        ):
            owners: dict[int, set[str]] = {}
            for name, value in iterator:
                owners.setdefault(id(value), set()).add(self._owner_for_name(name))
            split = [sorted(names) for names in owners.values() if len(names) > 1]
            if split:
                raise ValueError(f"cross-owner Qwen3 {kind} aliases cannot be streamed: {split[:4]}")
        for index, layer in enumerate(self.encoder.layers):
            if (not any(True for _ in layer.parameters())
                    and not any(True for _ in layer.buffers())):
                raise ValueError(f"Qwen3 decoder layer has no registered state: layers.{index}")

    def _assert_residency(self, active_index: int | None) -> None:
        for index, layer in enumerate(self.encoder.layers):
            active = index == active_index
            for name, value in list(layer.named_parameters()) + list(layer.named_buffers()):
                matches = compatible_device(value.device, self.device) if active else value.device.type == "meta"
                if not matches:
                    expected = self.device if active else "meta"
                    raise RuntimeError(
                        f"Qwen3 layer residency violation at layers.{index}.{name}: "
                        f"expected {expected}, found {value.device}")
        if self._resident_loaded:
            for child_name, child in self.encoder.named_children():
                if child_name == "layers":
                    continue
                for name, value in list(child.named_parameters()) + list(child.named_buffers()):
                    if not compatible_device(value.device, self.device):
                        raise RuntimeError(
                            f"Qwen3 resident tensor left {self.device}: {child_name}.{name}")
            for name, value in (list(self.encoder.named_parameters(recurse=False))
                                + list(self.encoder.named_buffers(recurse=False))):
                if not compatible_device(value.device, self.device):
                    raise RuntimeError(f"Qwen3 direct tensor left {self.device}: {name}")
        else:
            # Verify every owner, including resident embeddings/norm and direct
            # buffers, before declaring the text stage fully evicted.
            for name, value in list(self.encoder.named_parameters()) + list(self.encoder.named_buffers()):
                if value.device.type != "meta":
                    raise RuntimeError(f"Qwen3 text tensor remained resident after eviction: {name}")
            self.on_event("all_text_state_meta")
        if active_index is None:
            self.on_event("all_text_layers_inactive")

    def begin(self, tensors: Mapping[str, Any]) -> int:
        if self._source is not None or self._resident_loaded:
            raise RuntimeError("Qwen3 text streaming has already begun")
        if self.cancelled():
            raise InterruptedError("cancelled before Qwen3 resident-state load")
        projection = self.runtime_text_projection or {}
        self.runtime_memory_check(
            "text_resident_load_start",
            projected_target_bytes=projection.get("resident_target_bytes", 0),
            transfer_source_bytes=projection.get("resident_largest_source_bytes", 0),
            transfer_target_bytes=projection.get("resident_largest_target_bytes", 0),
        )
        self._source = tensors
        try:
            resident = _TensorSelectionView(
                tensors, include=lambda key: not key.startswith("layers."))
            loaded = stream_state_dict_to_device(
                self.encoder, resident, self.device,
                cancelled=self.cancelled,
                include_names=lambda name: not name.startswith("layers."),
            )
            self._resident_loaded = True
            initialize_supported_buffers(self.encoder, self.device)
            self._install_wrappers()
            self.runtime_memory_check("text_resident_loaded")
            self._assert_residency(None)
            self.on_event("resident_text_encoder_state_loaded", bytes=loaded,
                          layer_count=self.layer_count)
            return loaded
        except BaseException:
            self.abort()
            raise

    def _install_wrappers(self) -> None:
        if self._installed:
            raise RuntimeError("Qwen3 layer wrappers are already installed")
        layers = list(self.encoder.layers)
        if any("forward" in layer.__dict__ for layer in layers):
            raise RuntimeError("Qwen3 layer acquired an instance forward override")
        self._original_forwards.clear()
        for index, layer in enumerate(layers):
            original = layer.forward

            def wrapped(*args, _index=index, _layer=layer, _original=original, **kwargs):
                return self._invoke(_index, _layer, _original, args, kwargs)

            layer.forward = wrapped
            self._original_forwards.add(index)
        self._installed = True

    def _restore_wrappers(self) -> None:
        for index, layer in enumerate(self.encoder.layers):
            if index in self._original_forwards and "forward" in layer.__dict__:
                delattr(layer, "forward")
        self._original_forwards.clear()
        self._installed = False

    def _invoke(self, index: int, layer, original, args, kwargs):
        if self._source is None or not self._resident_loaded:
            raise RuntimeError("Qwen3 decoder layer invoked outside its staged text phase")
        if self._active is not None:
            raise RuntimeError("nested Qwen3 decoder execution is unsupported")
        if self.cancelled():
            raise InterruptedError("cancelled before Qwen3 layer materialization")
        block_projection = (self.runtime_text_projection or {}).get("layers", {}).get(
            f"layers.{index}", {})
        self.runtime_memory_check(
            f"text_layer_{index}_load_start",
            projected_target_bytes=block_projection.get("target_bytes", 0),
            transfer_source_bytes=block_projection.get("largest_source_bytes", 0),
            transfer_target_bytes=block_projection.get("largest_target_bytes", 0),
        )
        import torch
        if torch.is_grad_enabled():
            raise RuntimeError("streamed Qwen3 layers require inference_mode")
        self._assert_residency(None)
        prefix = f"layers.{index}."
        view = _TensorSelectionView(self._source, include=lambda _key: True, prefix=prefix)
        started = __import__("time").perf_counter()
        self.on_event("text_block_load_start", block=f"layers.{index}")
        try:
            # This is only verified checkpoint transfer. The upstream Qwen
            # layer forward still runs under the caller's MPS-only guard.
            with torch._C._DisableTorchDispatch():
                byte_count = stream_state_dict_to_device(
                    layer, view, self.device, self.cancelled)
            self._active = (index, layer)
            self._assert_residency(index)
            self.runtime_memory_check(f"text_layer_{index}_ready")
            self.on_event("text_block_loaded", block=f"layers.{index}", bytes=byte_count,
                          load_seconds=__import__("time").perf_counter() - started)
            result = original(*args, **kwargs)
            self.runtime_memory_check(f"text_layer_{index}_forward_complete")
            return result
        finally:
            try:
                if any(value.device.type != "meta"
                       for value in list(layer.parameters()) + list(layer.buffers())):
                    with torch._C._DisableTorchDispatch():
                        evict_module_to_meta(layer)
            finally:
                self._active = None
            self._assert_residency(None)
            self.on_event("text_block_evicted", block=f"layers.{index}")

    def finish(self) -> None:
        if self._active is not None:
            raise RuntimeError("cannot finish text streaming while a Qwen3 layer is active")
        if self._source is None:
            return
        try:
            self._restore_wrappers()
            if self._resident_loaded or any(
                    value.device.type != "meta"
                    for value in list(self.encoder.parameters()) + list(self.encoder.buffers())):
                evict_component(self.encoder)
            self._resident_loaded = False
            self._assert_residency(None)
            self.on_event("text_encoder_evicted")
        finally:
            self._source = None

    def abort(self) -> None:
        try:
            if self._active is not None:
                _, layer = self._active
                with __import__("torch")._C._DisableTorchDispatch():
                    evict_module_to_meta(layer)
                self._active = None
            self._restore_wrappers()
            if self._resident_loaded or any(
                    value.device.type != "meta"
                    for value in list(self.encoder.parameters()) + list(self.encoder.buffers())):
                with __import__("torch")._C._DisableTorchDispatch():
                    evict_component(self.encoder)
            self._resident_loaded = False
            self._assert_residency(None)
        finally:
            self._source = None
