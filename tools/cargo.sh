#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
if [ -x "$TASK_ROOT/.tooling/cargo/bin/cargo" ]; then
    export CARGO_HOME="$TASK_ROOT/.tooling/cargo"
    export RUSTUP_HOME="$TASK_ROOT/.tooling/rustup"
    TASK_CARGO="$CARGO_HOME/bin/cargo"
else
    TASK_CARGO=$(command -v cargo) || {
        echo "Cargo is unavailable. See docs/BUILDING.md." >&2
        exit 1
    }
fi
export CARGO_TARGET_DIR="$TASK_ROOT/target"
cd "$TASK_ROOT"
exec "$TASK_CARGO" "$@"
