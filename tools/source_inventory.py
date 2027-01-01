"""Inventory authored files without traversing excluded build/runtime trees."""
import os
import stat
from pathlib import Path
EXCLUDED={'.git','.tooling','target','out'}
def source_paths(root):
    root=Path(root)
    files=[]
    for directory,dirs,names in os.walk(root,followlinks=False):
        base=Path(directory)
        dirs[:]=[name for name in dirs if name!='__pycache__' and not (base==root and name in EXCLUDED)]
        if os.name == 'nt':
            # os.walk(followlinks=False) still descends through NTFS junctions.
            dirs[:] = [name for name in dirs
                       if (base / name).lstat().st_reparse_tag != stat.IO_REPARSE_TAG_MOUNT_POINT]
        for name in names:
            path=base/name
            if name!='__pycache__' and not (base==root and name in EXCLUDED) and path.is_file():
                files.append(path)
    # WindowsPath ordering folds case. Keep source evidence in the same order
    # as a case-sensitive checkout on macOS.
    return sorted(files, key=lambda path: path.relative_to(root).as_posix())
