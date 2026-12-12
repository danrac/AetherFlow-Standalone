#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
if [ -x "$TASK_ROOT/.tooling/cargo/bin/cargo" ]; then
    export CARGO_HOME=$(CDPATH= cd -- "$TASK_ROOT/.tooling/cargo" && pwd -P)
    export RUSTUP_HOME=$(CDPATH= cd -- "$TASK_ROOT/.tooling/rustup" && pwd -P)
    TASK_CARGO="$CARGO_HOME/bin/cargo"
else
    TASK_CARGO=$(command -v cargo) || {
        echo "Cargo is unavailable. See docs/BUILDING.md." >&2
        exit 1
    }
fi
# Use physical paths consistently for rustc and rustdoc dependency discovery.
mkdir -p "$TASK_ROOT/target"
export CARGO_TARGET_DIR=$(CDPATH= cd -- "$TASK_ROOT/target" && pwd -P)
cd "$TASK_ROOT"
exec "$TASK_CARGO" "$@"
