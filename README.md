# plan-refresher

A small Rust daemon that periodically pings Anthropic and OpenAI endpoints to keep
"coding-plan" quotas warm. Reads a YAML config describing one or more plans, fires
a single `"Hello! Who are you?"` request per plan on a cron schedule, logs the reply.

## Install (macOS, via launchd)

Three install paths — pick based on whether you want to build from source or skip the clone:

| Path | Command | Prerequisites | What happens |
|---|---|---|---|
| **Release** (recommended) | `./install.sh` | macOS only, no Rust needed | Downloads pre-built binary from GitHub Releases |
| **From source** | `./scripts/dev_install.sh` | macOS + Rust toolchain + Homebrew | Builds the binary locally with `cargo build --release` |
| **curl one-liner** | `curl -fsSL … \| bash` | macOS only, no Rust, no clone | Same as `./install.sh`; the installer (and its companion files) are fetched over HTTPS |

All three paths produce the same result: install to `~/.local/bin`, render the
launchd plist from the same template, seed `~/.plan-refresher/config.yaml`, and
`launchctl load -w` the agent.

### Quick start (release binary)

```bash
./install.sh                                   # latest release
./install.sh uninstall                         # tear it all down (state dir preserved)
```

After install:

```bash
$EDITOR ~/.plan-refresher/config.yaml          # add your real API keys
launchctl kickstart -k gui/$(id -u)/com.example.plan-refresher   # restart to pick up config
tail -F ~/.plan-refresher/plan-refresher.log   # watch requests
```

Pin a specific version: `./install.sh v0.1.0`.

### curl one-liner (no clone)

If you don't want to (or can't) clone the repo first, fetch `install.sh` straight
into bash. The installer detects stdin invocation and downloads the companion
files (`com.example.plan-refresher.plist`, `config.example.yaml`) to a temp
dir, so the rest of the install works exactly like the `./install.sh` path
above.

```bash
# Install latest release
curl -fsSL https://raw.githubusercontent.com/dkisser/plan-refresher/main/install.sh \
  | bash

# Pin to a specific tag — script and binary both pinned to v0.1.0
curl -fsSL https://raw.githubusercontent.com/dkisser/plan-refresher/v0.1.0/install.sh \
  | bash -s -- v0.1.0

# Uninstall
curl -fsSL https://raw.githubusercontent.com/dkisser/plan-refresher/main/install.sh \
  | bash -s -- uninstall
```

> The downloaded tarball is still verified against the release's `checksums.txt`
> (sha256) before being placed in `~/.local/bin`. The only thing not
> cryptographically verified is the installer script itself — for reproducible
> installs prefer the **pinned-tag** form above. As always, review
> [`install.sh`](./install.sh) before piping anything to `bash`.

### From source

```bash
./scripts/dev_install.sh                # cargo build --release + install + launchctl load + lefthook install
./scripts/dev_install.sh uninstall      # tear it all down (state dir preserved)
```

`scripts/dev_install.sh` also installs [lefthook](https://github.com/evilmartians/lefthook)
(via Homebrew if missing) and runs `lefthook install` so git hooks work out of the box.

What `install.sh` (and `scripts/dev_install.sh`) does:
1. Acquire the `plan-refresher` binary — either download the matched tarball from
   the GitHub release (with `sha256` verification) or `cargo build --release` it.
2. Copies the binary → `~/.local/bin/plan-refresher`
3. Creates `~/.plan-refresher/` (PID file, log file, config)
4. Seeds `~/.plan-refresher/config.yaml` from `config.example.yaml` (if missing)
5. Renders `com.example.plan-refresher.plist` with real paths and loads it via `launchctl load -w`

launchd auto-restarts the agent on crash. Manual control below.

## Subcommands

```
plan-refresher validate                # parse config, print plan summary, exit 0/1
plan-refresher run                     # foreground (use under launchd / cargo run)
plan-refresher start                   # daemonize: double-fork, write PID/log, return
plan-refresher stop                    # SIGTERM, wait up to 10s
plan-refresher status                  # PID, uptime, log path, config path; exit 3 if down
plan-refresher reload                  # SIGHUP → daemon re-reads config
plan-refresher logs [-f] [-n 50]       # tail the log file
```

Global flags: `--config <path>` (default `~/.plan-refresher/config.yaml`),
`--state-dir <path>` / `PLAN_REFRESHER_STATE_DIR` (default `~/.plan-refresher`).

## Config

```yaml
default_cron: "0 0 */5 * * *"   # every 5 hours on the hour; 6-field cron

plans:
  - name: anthropic-direct
    provider: anthropic          # "anthropic" or "openai"
    url: https://api.anthropic.com
    key: |
      sk-ant-api03-...
    model: claude-3-5-sonnet-latest
    # cron: optional per-plan override

  - name: anycoding-openai
    provider: openai
    url: https://api.anycoding.dev/v1
    key: |
      sk-...
    model: gpt-4o-mini
```

Cron expressions are 6-field (`sec min hour dom mon dow`). Examples:
- `"0 0 */5 * * *"` — every 5 hours on the hour
- `"*/30 * * * * *"` — every 30 seconds (useful for smoke-testing)
- `"0 17 3 * * *"` — every day at 03:17:00

## How refresh works

On each plan's cron tick, the daemon makes one HTTP call to that plan's `url`:

- **Anthropic**: `POST {url}/v1/messages` with `x-api-key` header, body
  `{model, max_tokens: 64, messages: [{role: "user", content: "Hello! Who are you?"}]}`
- **OpenAI**: `POST {url}/chat/completions` with `Authorization: Bearer …`, body
  `{model, max_tokens: 64, messages: [{role: "user", content: "Hello! Who are you?"}]}`

The first text reply is logged (truncated to 200 chars). On error, the daemon logs
the failure and waits for the next cron tick — no in-tick retries.

Most "coding-plan" gateways (AnyCoding, PackyCode, AiHubMix, etc.) expose an
OpenAI-compatible endpoint, so most plans use `provider: openai`.

## Development — linting & formatting

`rustfmt` is per-file (`rustfmt src/main.rs`). **Clippy is crate-wide by necessity**
(Rust's type system needs whole-crate context), so the Python/ruff equivalent of
`ruff check file.py` doesn't exist. The workaround is rust-analyzer in your editor,
which runs clippy incrementally as you type.

### Per-edit workflow (recommended)

| Editor | Setup |
|---|---|
| **VS Code** | Install [`rust-lang.rust-analyzer`](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer). The repo's `.vscode/settings.json` enables format-on-save + clippy-on-save automatically. |
| **Helix** | Built-in. `rust-analyzer` is the default LSP; format-on-save is on by default. |
| **Neovim** | `nvim-lspconfig` + [`rustaceanvim`](https://github.com/mrcjkb/rustaceanvim) (or `rust-tools.nvim`). |
| **Zed** | Built-in. |
| **Sublime** | `LSP-rust-analyzer` package. |
| **CLI / no editor** | `cargo install bacon && bacon clippy` — re-runs clippy on every save. |

### Manual per-file check

```bash
scripts/check.sh src/main.rs           # rustfmt just this file, then crate-wide clippy
scripts/check.sh src/main.rs src/cli.rs # same, multiple files
scripts/check.sh                        # whole-crate fmt --check + clippy (CI mode)
```

### Three layers of automation

| Layer | Tool | Runs on | Scope | Speed |
|---|---|---|---|---|
| **In editor** | rust-analyzer | every keystroke / save | per-file, incremental | instant |
| **Local hooks** | [lefthook](https://github.com/evilmartians/lefthook) | `git commit` / `git push` | staged files (fmt) + crate (clippy/test) | seconds |
| **CI** | [GitHub Actions](.github/workflows/ci.yml) | every push to `main` / every PR | full crate | minutes |

The local hooks give you fast feedback before you push; CI is the authoritative
gate that catches anything you (or a contributor) skipped with `--no-verify`.

### lefthook details

| Phase | Command(s) | Scope |
|---|---|---|
| pre-commit | `rustfmt --check` on staged files (via `scripts/fmt.sh`); auto-fixes + re-stages if needed | **per-file** |
| pre-commit | `cargo clippy --all-targets -- -D warnings` | crate-wide (parallel) |
| pre-push | `cargo test` | crate-wide |

To set up hooks in a fresh clone (also done by `scripts/dev_install.sh`):
```bash
brew install lefthook
lefthook install
```

To bypass a hook in an emergency: `git commit --no-verify`.

### GitHub Actions details

`.github/workflows/ci.yml` runs on `push` to `main` and on every PR:
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --all`

To make CI required before merge: GitHub repo → Settings → Branches → Branch protection
rules → Require status checks → select `Lint + Test`.

## Files & paths

| What | Where |
|---|---|
| Binary (after install) | `~/.local/bin/plan-refresher` |
| PID file | `~/.plan-refresher/plan-refresher.pid` |
| Daemon log | `~/.plan-refresher/plan-refresher.log` |
| Config | `~/.plan-refresher/config.yaml` |
| launchd plist | `~/Library/LaunchAgents/com.example.plan-refresher.plist` |
| launchd stdout/stderr | `~/.plan-refresher/launchd.out.log` / `launchd.err.log` |

Override the state dir globally with `PLAN_REFRESHER_STATE_DIR=/some/path`.

## Tests

```
cargo test
```

The `config` module has unit tests for parsing, provider validation, and required-field
checks. For an end-to-end smoke test, temporarily set `default_cron: "*/30 * * * * *"`
and watch `plan-refresher logs -f` for the first reply within ~30 seconds.
