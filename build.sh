#!/bin/sh
# Rebuild RustyPlayer and refresh the portable folder dist/RustyPlayer (exe + libmpv-2.dll).
set -e
cd "$(dirname "$0")"
SC="$HOME/.rustup/toolchains/stable-x86_64-pc-windows-gnu/lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained"
export PATH="$HOME/.cargo/bin:$PATH:$SC"
cargo build --release   # never `cargo update`: Cargo.lock pins are load-bearing (see build.rs)
mkdir -p dist/RustyPlayer
cp target/release/rustyplayer.exe dist/RustyPlayer/RustyPlayer.exe
[ -f dist/RustyPlayer/libmpv-2.dll ] || { echo "Put libmpv-2.dll (shinchiro mpv-dev-x86_64) in dist/RustyPlayer/"; exit 1; }
echo "Built: $(pwd)/dist/RustyPlayer/RustyPlayer.exe"
