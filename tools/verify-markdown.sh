#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# The Rust Programming Language, MIT OR Apache-2.0
rev=c976903459e37407cfa6964530ea3469957b3549
mkdir -p target/md-book
curl -fsSL --retry 2 "https://codeload.github.com/rust-lang/book/tar.gz/$rev" |
  tar -xz -C target/md-book --strip-components=1 --wildcards '*/src/*.md' '*/src/img/*'
cargo test --locked --test markdown rust_book_corpus -- --ignored --nocapture
