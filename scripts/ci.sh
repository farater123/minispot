#!/usr/bin/env bash
# Local equivalent of CI: formatting, lints and tests.
set -euo pipefail

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
