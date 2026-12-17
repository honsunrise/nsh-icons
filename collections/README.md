# Icon Collection Licensing Policy

Every icon package in `nsh-icons` separates **wrapper code** from **upstream artwork**:

- **Wrapper code & tooling**: Licensed under the repository's [MIT License](../LICENSE).
- **Icon artwork**: Retains its original upstream publisher license verbatim. No trademark rights are granted for brand or organization logos.

## Directory Layout

| Path | Role |
| --- | --- |
| `collections/licenses/<prefix>.txt` | Single audited source-of-truth for each approved publisher's verbatim upstream license and copyright notice. |
| `collections/policy.json` | Combined machine-readable licensing decisions, attribution, evidence URLs, and obligations for all collections. |
| `collections/policies/*.json` | Modular policy source shards merged into `policy.json`. |
| `collections/sources.json` & `sources.lock.json` | Direct upstream publisher recipes and SHA-256 content locks. |
| `crates/nsh-icons-<prefix>/THIRD-PARTY-LICENSE.txt` | Copy of `collections/licenses/<prefix>.txt` distributed inside each standalone Cargo / `nshm` package, alongside `NOTICE`. |
| `crates/nsh-icons-<prefix>/source/` | Complete corresponding source archive bundled inside GPL/copyleft packages for deterministic reproduction (`cargo run --manifest-path source/tools/collections/Cargo.toml --locked -- reproduce .`). |

## License Tiers

To make selection straightforward in the catalog workbench and downstream apps, collections are grouped into four practical tiers:

1. **Permissive (commercial-safe)**: `MIT`, `ISC`, `Apache-2.0`, `BSD-*`, `CC0-1.0`, `Unlicense`, `OFL-1.1` (retain copyright/license notice; OFL fonts cannot be resold standalone or under a reserved font name).
2. **Attribution (`CC-BY-*`)**: Commercial use and editing permitted with clear attribution to the upstream author.
3. **Copyleft (`GPL-*`, `AGPL-*`, `LGPL-*`, `CC-BY-SA-*`, `MPL-2.0`)**: Share-alike or corresponding-source obligations apply when redistributing or deriving works.
4. **Mixed / Restricted (`NC`, `ND`, or mixed per-icon sets)**: Includes non-commercial (`NC`), no-derivatives (`ND` — recoloring disabled automatically), or brand-logo sets with per-icon license expressions (`simple-icons`, `thesvg`, `thesvg-color`).

## Verification

All license files, per-icon overrides, and package manifests are verified in CI:

```bash
cargo test --manifest-path tools/collections/Cargo.toml --locked
cargo test --manifest-path tools/xtask/Cargo.toml --locked
cargo xtask website sync-icon-licenses --check
```

To verify a merged collection in a checkout, run the verifier against its root, not just one data package:

```bash
cargo xtask collections reproduce crates/nsh-icons-thesvg-color
```

For an unpacked merged `.crate`, extract all matching versioned part packages and pass their parent directory. The verifier checks part order, category tables, and the index, names and payload bytes of every shard; missing parts fail verification.

```bash
cargo run --manifest-path source/tools/collections/Cargo.toml --locked -- reproduce . --parts ../extracted-parts
```
