"""Private source-only candidate for bounded component checkpoint streaming.

No production generation worker imports this module. Tensor payloads are opened
on request and returned on the selected device; tests exercise CPU only.
"""
from __future__ import annotations

from collections.abc import Iterator, Mapping, Sequence
from pathlib import Path
import os
from typing import Any


def compatible_device(actual, expected) -> bool:
    """Compare accelerator identities while allowing an unindexed target.

    For example, requested ``mps`` accepts the active ``mps:0`` device, but
    requested ``mps:0`` does not accept ``mps:1``.
    """
    def parts(value):
        if hasattr(value, "type") and hasattr(value, "index"):
            return value.type, value.index
        text = str(value)
        kind, separator, index = text.partition(":")
        return kind, int(index) if separator else None

    actual_type, actual_index = parts(actual)
    expected_type, expected_index = parts(expected)
    return (actual_type == expected_type
            and (expected_index is None or actual_index == expected_index
                 or (actual_index is None and expected_index == 0)))


class DeviceSafeTensorMap(Mapping[str, Any]):
    """Index shard key metadata, then materialize one requested tensor only."""

    def __init__(self, shard_paths: Sequence[Path], *, device: str = "cpu", inventory=None,
                 cancelled=lambda: False):
        if not device or device == "meta":
            raise ValueError("a concrete target device is required")
        self._device = device
        self._verified = []
        from safetensors import safe_open

        self._files: dict[str, object] = {}
        paths = [Path(path) for path in shard_paths]
        if not paths:
            raise ValueError("at least one safetensors shard is required")
        try:
            for path in paths:
                if inventory is None:
                    source = path.resolve(strict=True)
                    if not source.is_file():
                        raise ValueError(f"not a regular safetensors shard: {source}")
                else:
                    # Keep the lexical manifest path. Resolving here would
                    # follow a symlink before the inventory's O_NOFOLLOW walk.
                    relative = Path(os.path.abspath(path)).relative_to(inventory.root_lexical).as_posix()
                    source = inventory.open_verified(relative, cancelled=cancelled)
                    self._verified.append(source)
                    source.check_stable()
                source_path = source.fd_path if hasattr(source, "fd_path") else str(source)
                with safe_open(source_path, framework="pt", device="cpu", backend="pread") as shard:
                    for key in shard.keys():
                        if key in self._files:
                            raise ValueError(f"duplicate tensor key across shards: {key}")
                        self._files[key] = source
        except BaseException:
            self.close()
            raise

    def __getitem__(self, key: str):
        from safetensors import safe_open

        source = self._files[key]
        if hasattr(source, "check_stable"):
            source.check_stable()
        source_path = source.fd_path if hasattr(source, "fd_path") else str(source)
        with safe_open(source_path, framework="pt", device=self._device, backend="pread") as shard:
            value = shard.get_tensor(key)
            if hasattr(source, "check_stable"):
                source.check_stable()
            return value

    def close(self):
        for source in self._verified:
            source.close()
        self._verified.clear()

    def __iter__(self) -> Iterator[str]:
        return iter(self._files)

    def __len__(self) -> int:
        return len(self._files)


class PrefixNormalizedTensorMap(Mapping[str, Any]):
    """View a uniformly prefixed checkpoint as base-model parameter names."""

    def __init__(self, source: DeviceSafeTensorMap, prefix: str):
        prefix = prefix.rstrip(".")
        if not prefix:
            raise ValueError("a nonempty checkpoint prefix is required")
        marker = prefix + "."
        keys = list(source)
        if not keys or any(not key.startswith(marker) for key in keys):
            raise ValueError("checkpoint keys do not uniformly use the requested prefix")
        normalized = [key[len(marker):] for key in keys]
        if len(set(normalized)) != len(normalized):
            raise ValueError("prefix normalization produced duplicate tensor keys")
        self._source = source
        self._prefix = marker
        self._keys = tuple(normalized)
        self._device = source._device

    def __getitem__(self, key: str):
        if key not in self._keys:
            raise KeyError(key)
        return self._source[self._prefix + key]

    def __iter__(self) -> Iterator[str]:
        return iter(self._keys)

    def __len__(self) -> int:
        return len(self._keys)

    def close(self):
        close = getattr(self._source, "close", None)
        if close is not None:
            close()


def _named_tensor_groups(module):
    """Return unique parameter/buffer groups while preserving aliases."""
    groups = []
    by_identity = {}
    from accelerate.utils.modeling import get_non_persistent_buffers
    nonpersistent = get_non_persistent_buffers(module, recurse=True, fqns=True)
    for kind, values in (
        ("parameter", module.named_parameters(remove_duplicate=False)),
        ("buffer", module.named_buffers(remove_duplicate=False)),
    ):
        for name, value in values:
            if kind == "buffer" and name in nonpersistent:
                continue
            ident = (kind, id(value))
            if ident not in by_identity:
                by_identity[ident] = len(groups)
                groups.append({"kind": kind, "names": [], "value": value})
            groups[by_identity[ident]]["names"].append(name)
    return groups


def _assign_alias(module, name: str, value, kind: str) -> None:
    parts = name.split(".")
    parent = module
    for part in parts[:-1]:
        parent = getattr(parent, part)
    slot = parts[-1]
    table = parent._parameters if kind == "parameter" else parent._buffers
    if slot not in table:
        raise ValueError(f"module no longer contains expected {kind}: {name}")
    table[slot] = value


def stream_state_dict_to_device(module, tensors: DeviceSafeTensorMap, device: str,
                                cancelled=lambda: False, include_names=None) -> int:
    """Populate a meta-initialized component one checkpoint tensor at a time.

    Checkpoint aliases (such as tied embedding/lm-head weights) are loaded once
    and rebound to the same Parameter object. Missing/extra names, duplicate
    sources for one alias group, shape errors, and unhandled shared parameter
    structure are refused. The return value is a byte count, not a peak-memory
    measurement.
    """
    from accelerate.utils import set_module_tensor_to_device

    if not compatible_device(tensors._device, device):
        raise ValueError("safetensors target device does not match module load device")
    state = module.state_dict()
    groups = _named_tensor_groups(module)
    all_expected_names = {name for group in groups for name in group["names"]}
    if all_expected_names != set(state):
        raise ValueError("module has unsupported or unregistered state entries")
    selected_groups = []
    for group in groups:
        included = [include_names is None or include_names(name) for name in group["names"]]
        if any(included) and not all(included):
            raise ValueError(f"tensor selection splits an alias group: {group['names']}")
        if all(included):
            selected_groups.append(group)
    expected_names = {name for group in selected_groups for name in group["names"]}
    mapped_names = set(tensors)
    missing_groups = []
    extra = mapped_names - expected_names
    selected = []
    for group in selected_groups:
        choices = sorted(set(group["names"]) & mapped_names)
        if len(choices) != 1:
            missing_groups.append(group["names"])
        else:
            selected.append((group, choices[0]))
    if missing_groups or extra:
        raise ValueError(f"checkpoint key mismatch (missing_groups={missing_groups[:8]}, extra={sorted(extra)[:8]})")

    total_bytes = 0
    for group, source_name in selected:
        if cancelled():
            raise InterruptedError("cancelled during component tensor streaming")
        value = tensors[source_name]
        ref = group["value"]
        if tuple(value.shape) != tuple(ref.shape):
            raise ValueError(f"checkpoint shape mismatch for {source_name}")
        total_bytes += value.numel() * value.element_size()
        set_module_tensor_to_device(module, source_name, device, value=value)
        loaded = getattr(module, source_name.split(".")[-1]) if "." not in source_name else None
        if loaded is None:
            parent = module
            parts = source_name.split(".")
            for part in parts:
                parent = getattr(parent, part)
            loaded = parent
        for alias_name in group["names"]:
            if alias_name != source_name:
                _assign_alias(module, alias_name, loaded, group["kind"])
        del value
    return total_bytes


def evict_module_to_meta(module) -> None:
    """Release component parameters and buffers after their inference phase."""
    from accelerate.utils import set_module_tensor_to_device

    for group in _named_tensor_groups(module):
        first = group["names"][0]
        set_module_tensor_to_device(module, first, "meta")
        parent = module
        for part in first.split("."):
            parent = getattr(parent, part)
        meta_value = parent
        for alias_name in group["names"][1:]:
            _assign_alias(module, alias_name, meta_value, group["kind"])
