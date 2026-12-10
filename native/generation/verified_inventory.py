"""Bounded, same-open-file model inventory verification for private staged loading."""
from __future__ import annotations

import hashlib
import json
import os
import pathlib
import re
import stat
import threading
from typing import Callable

MAX_MANIFEST_BYTES = 1 << 20
MAX_ENTRIES = 128
MAX_FILE_BYTES = 16 << 30
MAX_TOTAL_BYTES = 40 << 30
CHUNK_BYTES = 1 << 20
_HEX = re.compile(r"^[0-9a-f]{64}$")


def _identity(st):
    return (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)


class VerifiedFile:
    """A verified regular file kept open; readers use /dev/fd for this inode."""
    def __init__(self, fd: int, parent_fd: int, leaf: str, relative: str,
                 expected: str, identity: tuple[int, ...]):
        self.fd = fd
        self._parent_fd = parent_fd
        self._leaf = leaf
        self.relative = relative
        self.sha256 = expected
        self.identity = identity
        self.closed = False

    @property
    def fd_path(self) -> str:
        if self.closed:
            raise ValueError("verified file is closed")
        return f"/dev/fd/{self.fd}"

    def check_stable(self) -> None:
        if self.closed:
            raise ValueError("verified file is closed")
        opened = os.fstat(self.fd)
        named = os.stat(self._leaf, dir_fd=self._parent_fd, follow_symlinks=False)
        if not stat.S_ISREG(named.st_mode) or (named.st_dev, named.st_ino) != self.identity[:2]:
            raise ValueError(f"model path no longer names verified file: {self.relative}")
        if not stat.S_ISREG(opened.st_mode) or _identity(opened) != self.identity:
            raise ValueError(f"opened model file changed after verification: {self.relative}")
        if _identity(named) != self.identity:
            raise ValueError(f"model path metadata changed after verification: {self.relative}")

    def close(self) -> None:
        if self.closed:
            return
        self.closed = True
        os.close(self.fd)
        os.close(self._parent_fd)

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        self.close()


class VerifiedModelInventory:
    """Validate a bounded SHA manifest and open listed files without symlinks."""
    def __init__(self, root: pathlib.Path, *, manifest_name: str = "files.json",
                 max_file_bytes: int = MAX_FILE_BYTES,
                 max_total_bytes: int = MAX_TOTAL_BYTES):
        if os.name != "posix" or not hasattr(os, "O_NOFOLLOW") or not hasattr(os, "pread"):
            raise RuntimeError("same-open-file inventory requires POSIX no-follow/pread support")
        if not 1 <= max_file_bytes <= MAX_FILE_BYTES or not 1 <= max_total_bytes <= MAX_TOTAL_BYTES:
            raise ValueError("inventory byte bounds are invalid")
        # Keep the caller's lexical root for checking supplied paths before any
        # child component is resolved. Resolve only the root itself for the fd.
        self.root_lexical = pathlib.Path(os.path.abspath(os.fspath(root)))
        self.root = pathlib.Path(root).resolve(strict=True)
        self._root_fd = os.open(self.root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        self.max_file_bytes = max_file_bytes
        self.max_total_bytes = max_total_bytes
        try:
            raw = self._read_small_file(manifest_name, MAX_MANIFEST_BYTES)
            def reject_duplicate_object_keys(pairs):
                result = {}
                for key, value in pairs:
                    if key in result:
                        raise ValueError(f"duplicate model manifest key: {key}")
                    result[key] = value
                return result
            entries = json.loads(raw, object_pairs_hook=reject_duplicate_object_keys)
            if not isinstance(entries, dict) or not 1 <= len(entries) <= MAX_ENTRIES:
                raise ValueError("model files manifest must be a bounded nonempty object")
            total = 0
            normalized = {}
            for name, digest in entries.items():
                rel = self._relative(name)
                if rel in normalized or not isinstance(digest, str) or not _HEX.fullmatch(digest):
                    raise ValueError("model files manifest contains duplicate path or malformed SHA-256")
                normalized[rel] = digest
            self.entries = normalized
            self._verified_sizes = {}
            self._size_lock = threading.Lock()
        except BaseException:
            os.close(self._root_fd)
            self._root_fd = -1
            raise

    @staticmethod
    def _relative(value: str) -> str:
        if not isinstance(value, str) or not value or "\\" in value:
            raise ValueError("invalid model relative path")
        path = pathlib.PurePosixPath(value)
        if path.is_absolute() or any(part in ("", ".", "..") for part in path.parts):
            raise ValueError("model manifest path escapes its root")
        return path.as_posix()

    def _open_relative(self, relative: str):
        rel = self._relative(relative)
        parts = rel.split("/")
        current = os.dup(self._root_fd)
        try:
            for part in parts[:-1]:
                nxt = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=current)
                os.close(current)
                current = nxt
            fd = os.open(parts[-1], os.O_RDONLY | os.O_NOFOLLOW, dir_fd=current)
            return fd, current, parts[-1], rel
        except BaseException:
            os.close(current)
            raise

    def _read_small_file(self, relative: str, cap: int) -> bytes:
        fd, parent, leaf, rel = self._open_relative(relative)
        try:
            before = os.fstat(fd)
            if not stat.S_ISREG(before.st_mode) or before.st_size > cap:
                raise ValueError(f"manifest is not a bounded regular file: {rel}")
            data = bytearray()
            while len(data) < before.st_size:
                block = os.pread(fd, min(CHUNK_BYTES, before.st_size - len(data)), len(data))
                if not block:
                    raise ValueError(f"manifest was truncated while reading: {rel}")
                data.extend(block)
            after = os.fstat(fd)
            named = os.stat(leaf, dir_fd=parent, follow_symlinks=False)
            if _identity(before) != _identity(after) or _identity(after) != _identity(named):
                raise ValueError(f"manifest changed while reading: {rel}")
            return bytes(data)
        finally:
            os.close(fd)
            os.close(parent)

    def open_verified(self, relative: str, *, cancelled: Callable[[], bool] = lambda: False) -> VerifiedFile:
        rel = self._relative(relative)
        expected = self.entries.get(rel)
        if expected is None:
            raise ValueError(f"file is absent from model inventory: {rel}")
        fd, parent, leaf, rel = self._open_relative(rel)
        reserved = False
        try:
            before = os.fstat(fd)
            if not stat.S_ISREG(before.st_mode):
                raise ValueError(f"model payload is not a regular file: {rel}")
            if before.st_size < 0 or before.st_size > self.max_file_bytes:
                raise ValueError(f"model payload exceeds per-file limit: {rel}")
            with self._size_lock:
                current = self._verified_sizes.get(rel)
                if current is None:
                    if sum(self._verified_sizes.values()) + before.st_size > self.max_total_bytes:
                        raise ValueError("verified model payloads exceed aggregate byte limit")
                    self._verified_sizes[rel] = before.st_size
                    reserved = True
                elif current != before.st_size:
                    raise ValueError(f"model payload size changed across opens: {rel}")
            digest = hashlib.sha256()
            offset = 0
            while offset < before.st_size:
                if cancelled():
                    raise InterruptedError("cancelled during model inventory verification")
                block = os.pread(fd, min(CHUNK_BYTES, before.st_size - offset), offset)
                if not block:
                    raise ValueError(f"model payload truncated while hashing: {rel}")
                digest.update(block)
                offset += len(block)
            after = os.fstat(fd)
            named = os.stat(leaf, dir_fd=parent, follow_symlinks=False)
            ident = _identity(before)
            if ident != _identity(after) or ident != _identity(named):
                raise ValueError(f"model payload changed during inventory verification: {rel}")
            if digest.hexdigest() != expected:
                raise ValueError(f"model payload SHA-256 mismatch: {rel}")
            return VerifiedFile(fd, parent, leaf, rel, expected, ident)
        except BaseException:
            if reserved:
                with self._size_lock:
                    self._verified_sizes.pop(rel, None)
            os.close(fd)
            os.close(parent)
            raise

    def close(self):
        if self._root_fd >= 0:
            os.close(self._root_fd)
            self._root_fd = -1

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        self.close()
