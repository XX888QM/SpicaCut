#!/bin/sh
unset UPDATE UPDATE_GOLDEN YUNXIN_UPDATE_GOLDEN YUNXIN_WRITE_INPUTS YUNXIN_WRITE_FIELDS YUNXIN_WRITE_OPS YX_RECORDING_DIR
cd "$(dirname "$0")" || exit 2
build="$(cd .. && pwd)/target/UI"
export CARGO_TARGET_DIR="${YX_ACCEPT_TARGET:-$build}" CARGO_NET_OFFLINE=true
exec cargo run --quiet --target-dir "$build" -- "$@"
