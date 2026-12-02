set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

test:
    cd kotlin && ./gradlew test
    cd rust && cargo test --all-targets --all-features

lint:
    cd rust && cargo fmt --check
    cd rust && cargo clippy --all-targets --all-features -- -D warnings
    cd rust && cargo clippy --lib -- -D warnings -D clippy::unwrap_used -D clippy::panic
    cd rust && python3 tools/check_policy_boundary.py
    cd rust && python3 tools/check_std_only.py

export:
    cd kotlin && ./gradlew -q runExport > export.md
    cd rust && cargo run --quiet --bin export > export.md

ci: test lint
