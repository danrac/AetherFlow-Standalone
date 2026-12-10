"""Private MPS Z-Image blockwise checkpoint staging (not production-dispatched)."""
from __future__ import annotations

from collections.abc import Iterator, Mapping
from typing import Any, Callable

from lazy_safetensors import compatible_device, evict_module_to_meta, stream_state_dict_to_device
from staged_components import evict_zimage_rope_cache, initialize_zimage_rope_cache
from transformer_block_cache import rope_cache_bytes, transformer_runtime_state_bytes


BLOCK_GROUPS = ("noise_refiner", "context_refiner", "layers")
MAX_DIAGNOSTIC_CACHE_PREFIX = 28


class CachePressureRefusal(MemoryError):
    def __init__(self, phase: str, reason: str, snapshot: Mapping[str, Any] | None):
        super().__init__(f"live cache pressure check refused {phase}: {reason}")
        self.phase = phase
        self.reason = reason
        self.snapshot = dict(snapshot) if isinstance(snapshot, Mapping) else {}


def _contains_unregistered_tensor(value, registered: set[int], torch, seen=None) -> bool:
    if isinstance(value, torch.Tensor):
        return id(value) not in registered
    if isinstance(value, torch.nn.Module) or isinstance(value, (str, bytes, int, float, bool, type(None))):
        return False
    if seen is None:
        seen = set()
    identity = id(value)
    if identity in seen:
        return False
    seen.add(identity)
    if isinstance(value, Mapping):
        return any(_contains_unregistered_tensor(item, registered, torch, seen)
                   for item in value.values())
    if isinstance(value, (list, tuple, set, frozenset)):
        return any(_contains_unregistered_tensor(item, registered, torch, seen)
                   for item in value)
    return False


def runtime_block_target_bytes(transformer) -> dict[str, int]:
    """Count unique registered block parameters and buffers in target bytes."""
    result = {}
    for group in BLOCK_GROUPS:
        sequence = getattr(transformer, group, None)
        if sequence is None:
            raise ValueError(f"missing transformer block group {group}")
        for index, block in enumerate(sequence):
            seen = set()
            total = 0
            for _kind, values in (("parameter", block.named_parameters(remove_duplicate=False)),
                                  ("buffer", block.named_buffers(remove_duplicate=False))):
                for _name, value in values:
                    identity = id(value)
                    if identity in seen:
                        continue
                    seen.add(identity)
                    total += value.numel() * value.element_size()
            result[f"{group}.{index}"] = total
    return result


class TensorSelectionView(Mapping[str, Any]):
    """Immutable-key view over one already-verified/open component tensor map."""
    def __init__(self, source: Mapping[str, Any], *, include: Callable[[str], bool],
                 prefix: str = ""):
        self._source = source
        self._prefix = prefix
        self._keys = tuple(key[len(prefix):] for key in source
                           if key.startswith(prefix) and include(key))
        self._device = source._device
        if not self._keys:
            raise ValueError("checkpoint tensor selection is empty")
        if len(set(self._keys)) != len(self._keys):
            raise ValueError("checkpoint tensor selection produced duplicate names")

    def __getitem__(self, key: str):
        if key not in self._keys:
            raise KeyError(key)
        return self._source[self._prefix + key]

    def __iter__(self) -> Iterator[str]:
        return iter(self._keys)

    def __len__(self) -> int:
        return len(self._keys)


class StreamedZImageTransformer:
    """Keep non-block transformer state resident; stream each upstream block call.

    The upstream transformer controls order, number of invocations, timestep
    math, and every block operation. This object only materializes the exact
    block immediately before its existing ``forward`` and returns it to meta in
    ``finally``. A single component tensor map and verified inventory are
    reused throughout all nine denoising steps.
    """
    def __init__(self, transformer, *, device: str, cancelled=lambda: False,
                 on_event=lambda *_args, **_kwargs: None,
                 expected_group_counts: Mapping[str, int] | None = None,
                 cache_prefix_count: int = 0,
                 cache_budget_plan: Mapping[str, Any] | None = None,
                 cache_pressure_check: Callable[..., Mapping[str, Any]] | None = None,
                 protected_prompt_signature: tuple | None = None,
                 protected_prompt_state: Callable[[], tuple] | None = None,
                 release_unused_allocator_cache: Callable[[], None] | None = None):
        if not device or device == "meta":
            raise ValueError("a concrete transformer staging device is required")
        self.transformer = transformer
        self.device = device
        self.cancelled = cancelled
        self.on_event = on_event
        self._source: Mapping[str, Any] | None = None
        self._active: tuple[str, Any] | None = None
        self._small_loaded = False
        self._installed = False
        self._original_names: set[str] = set()
        self._block_prefixes: set[str] = set()
        self._blocks: dict[str, Any] = {}
        if type(cache_prefix_count) is not int or not 0 <= cache_prefix_count <= 28:
            raise ValueError("transformer cache prefix must be an integer from 0 through 28")
        self.cache_prefix_count = cache_prefix_count
        self._cache_order: tuple[str, ...] = ()
        self._cache_loaded: set[str] = set()
        self.cache_budget_plan = cache_budget_plan
        self.cache_pressure_check = cache_pressure_check
        self.protected_prompt_signature = protected_prompt_signature
        self.protected_prompt_state = protected_prompt_state
        self.release_unused_allocator_cache = release_unused_allocator_cache
        self._cache_degradation_attempted = False
        self._cache_degraded = False
        self.runtime_block_bytes: dict[str, int] = {}
        self.expected_group_counts = dict(expected_group_counts or {
            "noise_refiner": 2, "context_refiner": 2, "layers": 30,
        })
        if set(self.expected_group_counts) != set(BLOCK_GROUPS):
            raise ValueError("streamed Z-Image block groups must match the allowlist")
        if transformer.training:
            raise ValueError("streamed transformer must be in evaluation mode")
        if bool(getattr(transformer, "gradient_checkpointing", False)):
            raise ValueError("gradient checkpointing is unsupported for streamed inference")
        self._discover_and_validate()

    def _discover_and_validate(self):
        children = dict(self.transformer.named_children())
        expected_lengths = self.expected_group_counts
        if any(getattr(self.transformer, name, None) is not None
               for name in ("siglip_embedder", "siglip_refiner", "siglip_pad_token")):
            raise ValueError("SigLIP/Omni transformer configuration is unsupported")
        for group_name in BLOCK_GROUPS:
            group = children.get(group_name)
            if group is None or not hasattr(group, "__len__") or not hasattr(group, "__iter__"):
                raise ValueError(f"expected upstream block sequence {group_name}")
            if len(group) != expected_lengths[group_name]:
                raise ValueError(f"unexpected upstream block count in {group_name}: {len(group)}")
            for index, block in enumerate(group):
                prefix = f"{group_name}.{index}"
                if prefix in self._blocks:
                    raise ValueError("duplicate block path")
                self._blocks[prefix] = block
                self._block_prefixes.add(prefix + ".")
        if len(self._blocks) != 34:
            raise ValueError(f"expected 34 Z-Image blocks (2+2+30), found {len(self._blocks)}")
        canonical_order = tuple(self._blocks)
        self._cache_order = canonical_order[:self.cache_prefix_count]
        self.runtime_block_bytes, self.runtime_resident_bytes = (
            transformer_runtime_state_bytes(self.transformer))
        if self.cache_prefix_count:
            if self.cache_budget_plan is None or self.cache_budget_plan.get("cache_admissible") is not True:
                raise ValueError("a fresh admissible cache budget plan is required")
            if self.cache_budget_plan.get("selected_prefix_count") != self.cache_prefix_count:
                raise ValueError("cache count differs from the fresh budget plan")
            if self.cache_budget_plan.get("runtime_block_target_bytes") != self.runtime_block_bytes:
                raise ValueError("runtime parameter/buffer bytes differ from the budget plan")
            if self.cache_budget_plan.get("runtime_resident_target_bytes") != self.runtime_resident_bytes:
                raise ValueError("runtime resident parameter/buffer bytes differ from the budget plan")
            rope = getattr(self.transformer, "rope_embedder", None)
            if rope is None:
                actual_rope_bytes = 0
            else:
                actual_rope_bytes = rope_cache_bytes(rope.axes_dims, rope.axes_lens)
            if self.cache_budget_plan.get("rope_cache_bytes") != actual_rope_bytes:
                raise ValueError("RoPE bytes differ from the cache budget plan")
            if self.cache_pressure_check is None:
                raise ValueError("live main-thread pressure checks are required for cache residency")
            planned_prefix = self.cache_budget_plan.get("selected_prefix")
            if planned_prefix != list(self._cache_order):
                raise ValueError("cache budget plan prefix differs from canonical block order")
        elif self.cache_budget_plan is not None and self.cache_budget_plan.get("selected_prefix_count") != 0:
            raise ValueError("zero-cache stream cannot accept a nonzero cache plan")

        # Cache estimates include all registered parameters and buffers. Reject
        # unregistered tensor attributes that would otherwise escape accounting.
        if self.cache_prefix_count:
            import torch
            for prefix, block in self._blocks.items():
                for module_name, module in block.named_modules():
                    registered = {id(value) for value in module.parameters(recurse=False)}
                    registered.update(id(value) for value in module.buffers(recurse=False))
                    for attr, value in vars(module).items():
                        if _contains_unregistered_tensor(value, registered, torch):
                            raise ValueError(
                                f"unregistered tensor state cannot be cache-budgeted: {prefix}.{module_name}.{attr}")

        # Aliases wholly within one block are supported by the shared loader.
        # Cross-block or small/block aliases cannot be evicted independently.
        owners: dict[int, set[str]] = {}
        for name, value in (list(self.transformer.named_parameters(remove_duplicate=False))
                            + list(self.transformer.named_buffers(remove_duplicate=False))):
            owner = self._owner_for_name(name)
            owners.setdefault(id(value), set()).add(owner)
        split = [sorted(names) for names in owners.values() if len(names) > 1]
        if split:
            raise ValueError(f"cross-owner parameter/buffer aliases cannot be block-streamed: {split[:4]}")

        for prefix, block in self._blocks.items():
            if not any(True for _ in block.parameters()) and not any(True for _ in block.buffers()):
                raise ValueError(f"checkpoint block has no registered state: {prefix}")

    def _owner_for_name(self, name: str) -> str:
        for prefix in self._block_prefixes:
            if name.startswith(prefix):
                return prefix[:-1]
        return "resident"

    def _check_cache_pressure(self, phase: str, target_bytes: int, source_bytes: int):
        if not self.cache_prefix_count and not self._cache_degraded:
            return
        snapshot = self.cache_pressure_check(
            phase=phase, upcoming_target_bytes=int(target_bytes),
            upcoming_source_bytes=int(source_bytes))
        if not isinstance(snapshot, Mapping) or snapshot.get("admissible") is not True:
            reason = snapshot.get("reason", "invalid pressure-check result") if isinstance(
                snapshot, Mapping) else "invalid pressure-check result"
            self.on_event("cache_pressure_refused", phase=phase, reason=str(reason))
            raise CachePressureRefusal(phase, str(reason), snapshot)
        self.on_event("cache_pressure_checked", phase=phase, **{
            key: value for key, value in snapshot.items() if key != "admissible"})

    @staticmethod
    def _registered_state_signature(module, *, include=None):
        rows = []
        for kind, values in (("parameter", module.named_parameters(remove_duplicate=False)),
                             ("buffer", module.named_buffers(remove_duplicate=False))):
            for name, value in values:
                if include is None or include(name):
                    rows.append((kind, name, id(value), tuple(int(size) for size in value.shape),
                                 str(value.dtype), str(value.device)))
        return tuple(rows)

    def _resident_state_signature(self):
        return self._registered_state_signature(
            self.transformer,
            include=lambda name: self._owner_for_name(name) == "resident")

    def _release_allocator_cache(self):
        if self.release_unused_allocator_cache is not None:
            self.release_unused_allocator_cache()
            return
        if not self.device.startswith("mps"):
            raise RuntimeError("allocator cache release is only defined for the MPS device")
        import torch
        torch.mps.synchronize()
        torch.mps.empty_cache()
        torch.mps.synchronize()

    def _degrade_cache_to_zero(self, *, prefix: str, refusal: MemoryError,
                               allow_empty_cache: bool = False):
        """Drop only inactive cached blocks once, then recheck the unchanged guard."""
        if self._cache_degradation_attempted:
            raise refusal
        if self.cancelled():
            raise InterruptedError("cancelled before inactive cache degradation")
        if (self._active is not None or not self._small_loaded or self._source is None
                or (not self._cache_loaded and not allow_empty_cache)):
            raise refusal
        if (self.protected_prompt_signature is None
                or self.protected_prompt_state is None):
            raise refusal
        self._assert_residency(None)
        prompt_before = self.protected_prompt_state()
        if prompt_before != self.protected_prompt_signature:
            raise RuntimeError("retained prompt identity changed before cache degradation")
        resident_before = self._resident_state_signature()
        cached_before = sorted(self._cache_loaded)
        before_count = len(cached_before)
        before_bytes = sum(self.runtime_block_bytes[name] for name in cached_before)
        refusal_snapshot = getattr(refusal, "snapshot", {})
        self._cache_degradation_attempted = True
        self.on_event("cache_degradation_started", block=prefix, reason=str(refusal),
                      cached_blocks=cached_before, cached_block_count=before_count,
                      cached_target_bytes=before_bytes, active_block=None,
                      pressure_before=dict(refusal_snapshot))

        # Do not interrupt this ownership cleanup midway. A cancellation noticed
        # after eviction still leaves every cache-owned block on meta.
        import torch
        # Only the trusted metadata replacement is exempt from the MPS-only
        # dispatch guard. Pressure callbacks and forward math stay guarded.
        with torch._C._DisableTorchDispatch():
            for name in cached_before:
                evict_module_to_meta(self._blocks[name])
        self._cache_loaded.clear()
        self._assert_residency(None)
        if self._resident_state_signature() != resident_before:
            raise RuntimeError("resident transformer state changed during cache degradation")
        if self.protected_prompt_state() != prompt_before:
            raise RuntimeError("retained prompt identity changed during cache degradation")
        if cached_before:
            self._release_allocator_cache()
        self._assert_residency(None)
        if self._resident_state_signature() != resident_before:
            raise RuntimeError("resident transformer state changed during allocator cache release")
        if self.protected_prompt_state() != prompt_before:
            raise RuntimeError("retained prompt identity changed during allocator cache release")
        if self.cancelled():
            self._cache_degraded = True
            self.cache_prefix_count = 0
            self._cache_order = ()
            self.on_event("cache_degradation_cancelled", block=prefix,
                          cached_block_count=0, cached_target_bytes=0)
            raise InterruptedError("cancelled after inactive cache eviction")

        # Keep all original thresholds and reserves. Recheck with the same live
        # callback and the exact upcoming block/source transfer sizes.
        self._cache_degraded = True
        self.cache_prefix_count = 0
        self._cache_order = ()
        target_bytes = self.runtime_block_bytes[prefix]
        source_bytes = int(self.cache_budget_plan["maximum_source_tensor_bytes"])
        try:
            after = self.cache_pressure_check(
                phase="streamed_block_load", upcoming_target_bytes=target_bytes,
                upcoming_source_bytes=source_bytes)
        except BaseException as error:
            self.on_event("cache_degradation_recheck_error", block=prefix,
                          cached_block_count=0, cached_target_bytes=0,
                          error=type(error).__name__)
            raise
        admitted = isinstance(after, Mapping) and after.get("admissible") is True
        self.on_event("cache_degradation_completed", block=prefix,
                      cached_block_count=0, cached_target_bytes=0,
                      pressure_after=dict(after) if isinstance(after, Mapping) else {},
                      admitted=admitted, reason=(None if admitted else
                          (after.get("reason", "invalid pressure-check result")
                           if isinstance(after, Mapping) else "invalid pressure-check result")))
        if not admitted:
            reason = (after.get("reason", "invalid pressure-check result")
                      if isinstance(after, Mapping) else "invalid pressure-check result")
            self.on_event("cache_pressure_refused", phase="streamed_block_load",
                          reason=str(reason))
            raise MemoryError(f"live cache pressure check refused streamed_block_load: {reason}")
        self.on_event("cache_pressure_checked", phase="streamed_block_load", **{
            key: value for key, value in after.items() if key != "admissible"})

    def _assert_residency(self, active_prefix: str | None):
        expected_resident = set(self._cache_loaded)
        if active_prefix is not None:
            expected_resident.add(active_prefix)
        for prefix, block in self._blocks.items():
            active = prefix in expected_resident
            for name, value in list(block.named_parameters()) + list(block.named_buffers()):
                matches = (compatible_device(value.device, self.device) if active
                           else value.device.type == "meta")
                if not matches:
                    raise RuntimeError(
                        f"block residency violation at {prefix}.{name}: expected "
                        f"{self.device if active else 'meta'}, found {value.device}")
        if self._small_loaded:
            block_children = set(BLOCK_GROUPS)
            for child_name, child in self.transformer.named_children():
                if child_name in block_children:
                    continue
                for name, value in list(child.named_parameters()) + list(child.named_buffers()):
                    if not compatible_device(value.device, self.device):
                        raise RuntimeError(f"resident transformer state left device: {child_name}.{name}")
            for name, value in (list(self.transformer.named_parameters(recurse=False))
                                + list(self.transformer.named_buffers(recurse=False))):
                if not compatible_device(value.device, self.device):
                    raise RuntimeError(f"resident direct tensor left device: {name}")
            rope = getattr(self.transformer, "rope_embedder", None)
            if rope is not None:
                tables = getattr(rope, "freqs_cis", None)
                if tables is None or any(table.device.type != self.device.split(":", 1)[0]
                                         for table in tables):
                    raise RuntimeError("Z-Image RoPE cache is not resident on the execution device")
        else:
            rope = getattr(self.transformer, "rope_embedder", None)
            if rope is not None and getattr(rope, "freqs_cis", None) is not None:
                raise RuntimeError("inactive transformer retained Z-Image RoPE cache")
        if active_prefix is None:
            if self._cache_loaded:
                self.on_event("no_block_in_flight",
                              cached_blocks=sorted(self._cache_loaded),
                              cached_target_bytes=sum(self.runtime_block_bytes[name]
                                                      for name in self._cache_loaded),
                              all_other_blocks_meta=True)
            else:
                # Preserve the original zero-cache event contract.
                self.on_event("all_blocks_inactive")

    def assert_accounted_residency(self, active_prefix: str | None):
        """Check every block against the active plus explicitly cached set."""
        self._assert_residency(active_prefix)

    def begin(self, tensors: Mapping[str, Any]) -> int:
        if self._source is not None or self._small_loaded:
            raise RuntimeError("transformer streaming has already begun")
        if self.cancelled():
            raise InterruptedError("cancelled before transformer resident-state load")
        self._source = tensors
        block_children = set(BLOCK_GROUPS)
        view = TensorSelectionView(
            tensors,
            include=lambda key: key.split(".", 1)[0] not in block_children,
        )
        def include_small(name):
            return name.split(".", 1)[0] not in block_children
        try:
            loaded = stream_state_dict_to_device(
                self.transformer, view, self.device, self.cancelled,
                include_names=include_small)
            self._small_loaded = True
            self._install_wrappers()
            rope_bytes = initialize_zimage_rope_cache(self.transformer, self.device)
            if self.cache_budget_plan is not None and self.cache_budget_plan.get(
                    "rope_cache_bytes") != rope_bytes:
                raise RuntimeError("initialized RoPE bytes differ from the fresh cache plan")
            if self._cache_order:
                import torch
                for prefix in self._cache_order:
                    if self.cancelled():
                        raise InterruptedError("cancelled during transformer cache preload")
                    block = self._blocks[prefix]
                    try:
                        self._check_cache_pressure(
                            "cache_preload", self.runtime_block_bytes[prefix],
                            int(self.cache_budget_plan["maximum_source_tensor_bytes"]))
                    except CachePressureRefusal as refusal:
                        # Optional prefix residency must not abort a workload
                        # that the same live guard admits with zero cache.
                        self._degrade_cache_to_zero(
                            prefix=prefix, refusal=refusal, allow_empty_cache=True)
                        break
                    view = TensorSelectionView(self._source, include=lambda _key: True,
                                               prefix=prefix + ".")
                    with torch._C._DisableTorchDispatch():
                        byte_count = stream_state_dict_to_device(
                            block, view, self.device, self.cancelled)
                    self._cache_loaded.add(prefix)
                    self._assert_residency(None)
                    self.on_event("block_cached", block=prefix, bytes=byte_count)
            self._assert_residency(None)
            self.on_event("resident_transformer_state_loaded", bytes=loaded,
                          rope_bytes=rope_bytes, cached_blocks=len(self._cache_loaded),
                          cached_target_bytes=sum(self.runtime_block_bytes[name]
                                                  for name in self._cache_loaded))
            return loaded
        except BaseException:
            self._restore_wrappers()
            # The shared loader can fail after materializing some entries but
            # before returning, so `_small_loaded` is not a safe cleanup flag.
            evict_module_to_meta(self.transformer)
            evict_zimage_rope_cache(self.transformer)
            self._small_loaded = False
            self._cache_loaded.clear()
            self._source = None
            raise

    def _install_wrappers(self):
        if self._installed:
            raise RuntimeError("block wrappers already installed")
        # Validate every target before mutating any block. If a later block
        # already has an instance override, installation remains all-or-none.
        existing = [prefix for prefix, block in self._blocks.items()
                    if "forward" in block.__dict__]
        if existing:
            raise RuntimeError(f"block already has an instance forward override: {existing[0]}")
        self._original_names.clear()
        for prefix, block in self._blocks.items():
            original = block.forward
            def wrapped(*args, _prefix=prefix, _block=block, _original=original, **kwargs):
                return self._invoke(_prefix, _block, _original, args, kwargs)
            block.forward = wrapped
            self._original_names.add(prefix)
        self._installed = True

    def _restore_wrappers(self):
        for prefix, block in self._blocks.items():
            if prefix in self._original_names and "forward" in block.__dict__:
                delattr(block, "forward")
        self._original_names.clear()
        self._installed = False

    def _invoke(self, prefix: str, block, original, args, kwargs):
        if self._source is None or not self._small_loaded:
            raise RuntimeError("transformer block invoked outside its staged phase")
        if self._active is not None:
            raise RuntimeError("nested transformer block execution is unsupported")
        if self.cancelled():
            raise InterruptedError("cancelled before transformer block materialization")
        import torch
        if torch.is_grad_enabled():
            raise RuntimeError("streamed transformer blocks require inference_mode")
        self._assert_residency(None)
        cached = prefix in self._cache_loaded
        view = TensorSelectionView(
            self._source, include=lambda _key: True, prefix=prefix + ".")
        started = __import__("time").perf_counter()
        byte_count = 0
        if self.cache_prefix_count or self._cache_degraded:
            try:
                if cached:
                    self._check_cache_pressure("cached_forward", 0, 0)
                else:
                    self._check_cache_pressure(
                        "streamed_block_load", self.runtime_block_bytes[prefix],
                        int(self.cache_budget_plan["maximum_source_tensor_bytes"]))
            except CachePressureRefusal as refusal:
                self._degrade_cache_to_zero(prefix=prefix, refusal=refusal)
                cached = False
        if not cached:
            self.on_event("block_load_start", block=prefix)
        try:
            if not cached:
                # Only verified checkpoint materialization is exempt. The
                # original block forward remains under the MPS-only guard.
                with torch._C._DisableTorchDispatch():
                    byte_count = stream_state_dict_to_device(
                        block, view, self.device, self.cancelled)
            self._active = (prefix, block)
            self.assert_accounted_residency(prefix)
            self.on_event("block_cache_hit" if cached else "block_loaded",
                          block=prefix, bytes=byte_count,
                          load_seconds=(0.0 if cached else
                                        __import__("time").perf_counter() - started))
            return original(*args, **kwargs)
        finally:
            try:
                if not cached and any(value.device.type != "meta"
                       for value in list(block.parameters()) + list(block.buffers())):
                    # Trusted metadata-only storage disposal; callbacks and
                    # inference math remain guarded.
                    with torch._C._DisableTorchDispatch():
                        evict_module_to_meta(block)
            finally:
                self._active = None
            self._assert_residency(None)
            if not cached:
                self.on_event("block_evicted", block=prefix)

    def _evict_resident_state(self):
        # The block groups may already be meta; whole-module eviction is safe
        # and preserves the shared loader's alias/buffer handling.
        evict_module_to_meta(self.transformer)
        self._small_loaded = False

    def finish(self):
        if self._active is not None:
            raise RuntimeError("cannot finish while a transformer block is active")
        if self._source is None:
            return
        try:
            self._restore_wrappers()
            self._evict_resident_state()
            evict_zimage_rope_cache(self.transformer)
            self._cache_loaded.clear()
            self._assert_residency(None)
            self.on_event("transformer_evicted")
            self.on_event("all_blocks_meta", verified=True)
        finally:
            self._source = None

    def abort(self):
        try:
            if self._active is not None:
                prefix, block = self._active
                evict_module_to_meta(block)
                self._active = None
            self._restore_wrappers()
            if self._small_loaded:
                self._evict_resident_state()
            evict_zimage_rope_cache(self.transformer)
            self._cache_loaded.clear()
            self._assert_residency(None)
            self.on_event("all_blocks_meta", verified=True)
        finally:
            self._source = None
