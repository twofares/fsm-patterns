# fsm-patterns

Teaching sample of classical finite-state machines, a little hierarchy and concurrency, and CSP-style refusal, written as ordinary code with no state-machine engine. There are two implementations of the same examples.

| Implementation | Folder | Start here | Docs | Generated tables |
|----------------|--------|------------|------|------------------|
| Kotlin | `kotlin/` | [kotlin/README.md](kotlin/README.md) | [kotlin/docs/](kotlin/docs/) | [kotlin/export.md](kotlin/export.md) |
| Rust | `rust/` | [rust/README.md](rust/README.md) | [rust/docs/](rust/docs/) | [rust/export.md](rust/export.md) |

The Kotlin `export.md` is the oracle. The Rust cross-check test reads `../kotlin/export.md`.

# Commands

From this folder, with just:

```bash
just test
just lint
just ci
just export
```

- `just test` runs the Kotlin tests (`./gradlew test`) and the Rust tests (`cargo test`).
- `just lint` runs Rust fmt, both clippy runs and the two `tools/check_*.py` scripts.
- `just ci` runs test and lint.
- `just export` regenerates both `export.md` files.

Kotlin needs JDK 17 to 21. Rust needs the toolchain named in `rust/rust-toolchain.toml`.
