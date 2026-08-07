# Agents / contributor guide

This file covers everything needed to *work on* `plan-refresher` — formatting,
linting, git hooks, CI, and tests. If you just want to *run* it, see
[`README.md`](./README.md).

`rustfmt` is per-file (`rustfmt src/main.rs`). **Clippy is crate-wide by
necessity** (Rust's type system needs whole-crate context), so the Python/ruff
equivalent of `ruff check file.py` doesn't exist. The workaround is
rust-analyzer in your editor, which runs clippy incrementally as you type.

## Per-edit workflow (recommended)

| Editor | Setup |
|---|---|
| **VS Code** | Install [`rust-lang.rust-analyzer`](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer). The repo's `.vscode/settings.json` enables format-on-save + clippy-on-save automatically. |
| **Helix** | Built-in. `rust-analyzer` is the default LSP; format-on-save is on by default. |
| **Neovim** | `nvim-lspconfig` + [`rustaceanvim`](https://github.com/mrcjkb/rustaceanvim) (or `rust-tools.nvim`). |
| **Zed** | Built-in. |
| **Sublime** | `LSP-rust-analyzer` package. |
| **CLI / no editor** | `cargo install bacon && bacon clippy` — re-runs clippy on every save. |

## Manual per-file check

When you want a quick confidence check without your editor's LSP:

```bash
scripts/check.sh src/main.rs           # rustfmt just this file, then crate-wide clippy
scripts/check.sh src/main.rs src/cli.rs # same, multiple files
scripts/check.sh                        # whole-crate fmt --check + clippy (CI mode)
```

When file arguments are given, `scripts/check.sh` runs `rustfmt` on *just* those
files (so it's fast). Clippy is always crate-wide, since it can't be scoped
per-file.

## Three layers of automation

| Layer | Tool | Runs on | Scope | Speed |
|---|---|---|---|---|
| **In editor** | rust-analyzer | every keystroke / save | per-file, incremental | instant |
| **Local hooks** | [lefthook](https://github.com/evilmartians/lefthook) | `git commit` / `git push` | staged files (fmt) + crate (clippy/test) | seconds |
| **CI** | [GitHub Actions](.github/workflows/ci.yml) | every push to `main` / every PR | full crate | minutes |

The local hooks give you fast feedback before you push; CI is the authoritative
gate that catches anything you (or a contributor) skipped with `--no-verify`.

## lefthook details

| Phase | Command(s) | Scope |
|---|---|---|
| pre-commit | `rustfmt --check` on staged files (via `scripts/fmt.sh`); auto-fixes + re-stages if needed | **per-file** |
| pre-commit | `cargo clippy --all-targets -- -D warnings` | crate-wide (parallel) |
| pre-push | `cargo test` | crate-wide |

To set up hooks in a fresh clone (also done automatically by `scripts/dev_install.sh`):

```bash
brew install lefthook
lefthook install
```

To bypass a hook in an emergency: `git commit --no-verify`.

## GitHub Actions details

`.github/workflows/ci.yml` runs on `push` to `main` and on every PR:

- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --all`

To make CI required before merge: GitHub repo → Settings → Branches → Branch
protection rules → Require status checks → select `Lint + Test`.

## Tests

```
cargo test
```

The `config` module has unit tests for parsing, provider validation, and
required-field checks.

### End-to-end smoke test

For a real network round-trip, set a fast cron on one plan and tail the log:

```yaml
default_cron: "*/30 * * * * *"   # every 30 seconds
```

```bash
launchctl kickstart -k gui/$(id -u)/com.example.plan-refresher
tail -F ~/.plan-refresher/plan-refresher.log
```

You should see the first reply within ~30 seconds. Revert the cron and
restart when done — `*/30` will quickly eat your quota.
