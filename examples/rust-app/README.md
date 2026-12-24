# Standalone Rust NSH Example

Independent NSH 0.11 Rust application consuming `nsh-icons-core` (`icon`, `icon_with`, `labeled_icon`, `icon_set!`), `nsh-icons-lucide`, `nsh-icons-kubai` (hover animation), and `nsh-icons-tabler`.

## Run & Test

```sh
cargo test --manifest-path native/Cargo.toml
nsh test
```

## Using in an External App

In your own Rust NSH application's `Cargo.toml`, depend on the published crates rather than a local relative path:

```toml
[dependencies]
nsh-core = "0.11.0"
nsh-icons-core = "0.1.0"
nsh-icons-lucide = "0.1.0"
nsh-icons-kubai = "0.1.0"
nsh-icons-tabler = "0.1.0"
```
