#!/usr/bin/env bash
# Собирает игры в assets/wasm/games.wasm, откуда их берёт Hugo.
set -euo pipefail
cd "$(dirname "$0")"

cargo build --locked --release --target wasm32-unknown-unknown
mkdir -p ../assets/wasm
cp target/wasm32-unknown-unknown/release/games.wasm ../assets/wasm/games.wasm
