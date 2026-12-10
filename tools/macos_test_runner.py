"""Run a Cargo test binary without scanning its crowded deps directory on macOS."""

import os
from pathlib import Path
import shutil
import sys


def main():
    directory, executable, *arguments = sys.argv[1:]
    source = Path(executable).resolve(strict=True)
    staged = Path(directory).resolve(strict=True) / source.name
    # A targeted rerun may reuse the runner directory. Never copy over
    # an existing hard link, which could overwrite the built executable.
    if staged.exists() and not staged.samefile(source):
        staged.unlink()
    if not staged.exists():
        try:
            os.link(source, staged)
        except OSError:
            # Filesystems without hard links can still use the same runner.
            shutil.copy2(source, staged)
    os.execv(staged, [str(staged), *arguments])


if __name__ == "__main__":
    main()
