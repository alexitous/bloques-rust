#!/bin/sh
# Compila el juego a WebAssembly y lo deja en web/game.wasm
set -e
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/bloques.wasm web/game.wasm
ls -l web/game.wasm
