#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p target
export BLOOD_CPU="${BLOOD_CPU:-x86-64-v3}"
export RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=$BLOOD_CPU"
export ENGINE_ROOM_METRICS_OUT="${ENGINE_ROOM_METRICS_OUT:-$(mktemp "$PWD/target/metrics.XXXXXX.jsonl")}"
echo "$ENGINE_ROOM_METRICS_OUT"
rustc --version
blood --version
cargo run --release --locked
