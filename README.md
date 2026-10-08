# plan-refresher

[![CI](https://github.com/dkisser/plan-refresher/actions/workflows/ci.yml/badge.svg)](https://github.com/dkisser/plan-refresher/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/dkisser/plan-refresher)](https://github.com/dkisser/plan-refresher/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Coverage](https://coveralls.io/repos/github/dkisser/plan-refresher/badge.svg?branch=main)](https://coveralls.io/github/dkisser/plan-refresher)

A lightweight Rust daemon that runs as a macOS `launchd` agent and periodically pings
Anthropic, OpenAI, and OpenAI-compatible endpoints to keep **coding-plan** API quotas
warm. Reads a YAML config describing one or more plans, fires a single
`"Hello! Who are you?"` request per plan on a cron schedule, and logs the reply.

## What it does

- Keeps **Anthropic** and **OpenAI** coding-plan quotas warm by sending one tiny request per plan on a cron schedule.
- Runs as a macOS `launchd` agent, so it starts automatically and survives reboots.
- Supports OpenAI-compatible proxies (AnyCoding, PackyCode, AiHubMix, etc.) through a single provider config.
- Validates config before going live (`plan-refresher validate`) and reloads without restart (`plan-refresher reload`).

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

## Quick start

The whole flow in 5 steps: install → edit → **validate** → reload → watch.
The `validate` step is the important one — it parses your config and prints a
summary without making any network calls, so you can catch typos and missing
keys before the daemon spins up.

```bash
# 1. Install
./install.sh                                # latest release
#   or, from source:  ./scripts/dev_install.sh
#   or, no clone:     curl -fsSL https://raw.githubusercontent.com/dkisser/plan-refresher/main/install.sh | bash

# 2. Add your API keys
$EDITOR ~/.plan-refresher/config.yaml

# 3. Test the config (parse + sanity check, no network)
plan-refresher validate                     # exits 0 on success, 1 on error

# 4. Let the daemon pick up the new config in place (SIGHUP, no process restart)
plan-refresher reload

# 5. Watch requests fire
tail -F ~/.plan-refresher/plan-refresher.log
```

> After the install, `launchctl load -w` already started the daemon via `RunAtLoad`,
> so step 4 is only needed when you change the config after that. For a full
> process restart (e.g. after upgrading the binary), use `launchctl kickstart -k`
> as described under [Restarting the daemon](#restarting-the-daemon) below.
```

Pin a specific version: `./install.sh v0.1.0`.
Uninstall: `./install.sh uninstall` (state dir is preserved).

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

Use this when you're hacking on the binary itself. Beyond just installing, it
also wires up [lefthook](https://github.com/evilmartians/lefthook) so the git
hooks documented in `AGENTS.md` run on commit and push.

```bash
./scripts/dev_install.sh                # cargo build --release + install + launchctl load + lefthook install
./scripts/dev_install.sh uninstall      # tear it all down (state dir preserved)
```

### What the installer does

1. Acquire the `plan-refresher` binary — either download the matched tarball from
   the GitHub release (with `sha256` verification) or `cargo build --release` it.
2. Copy the binary → `~/.local/bin/plan-refresher`
3. Create `~/.plan-refresher/` (PID file, log file, config)
4. Seed `~/.plan-refresher/config.yaml` from `config.example.yaml` (if missing)
5. Render `com.example.plan-refresher.plist` with real paths and load it via `launchctl load -w`

launchd auto-restarts the agent on crash.

## Restarting the daemon

The plist `RunAtLoad=true` already starts the daemon on install, so you don't
normally need to start it yourself. When you change config, use `reload`
(in-process SIGHUP):

```bash
plan-refresher reload         # exit 0, daemon re-reads config and rebuilds the scheduler
```

The launchd plist also watches `~/.plan-refresher/config.yaml`, so editing the
config will automatically restart the daemon. If you disabled or reloaded the
plist manually and the watch path is not active, use `reload` above, or do a
hard restart through launchd (for example after upgrading the binary):

```bash
launchctl kickstart -k gui/$(id -u)/com.example.plan-refresher
```

Two caveats for `kickstart -k`:

- **Don't use it just to reload config** — it sends SIGTERM, the daemon exits
  cleanly, and the plist's `KeepAlive: SuccessfulExit: false` means launchd
  won't auto-restart it. `kickstart` *should* then kick off a new instance,
  but on macOS 13/14 that path is flaky and you can end up with no daemon
  running and a moment of downtime. `reload` is faster, safer, and in-place.
- **macOS 14+ TCC**: `ps` / `kill -0` from a sandboxed terminal return
  "Operation not permitted", so you can't easily introspect the process from
  your shell. Verify state with `launchctl print gui/$(id -u)/com.example.plan-refresher`
  and watch the log file instead.

Status check (works regardless of TCC):

```bash
plan-refresher status          # PID, uptime, log path, config path; exit 3 if down
plan-refresher logs -f         # tail the daemon log
```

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

> **Tip — manual control without `launchctl`:** the `start` / `stop` / `status`
> / `reload` / `logs` subcommands work against any running instance and don't
> need to go through launchd. Useful for one-off tests.

## Config

```yaml
default_cron: "0 0 1/5 * * *"   # every 5 hours starting at 1 AM; 6-field cron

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
- `"0 0 1/5 * * *"` — every 5 hours starting at 1 AM
- `"*/30 * * * * *"` — every 30 seconds (useful for smoke-testing)
- `"0 17 3 * * *"` — every day at 03:17:00

By default cron times are interpreted in **UTC**. You can set a global timezone
in `config.yaml`:

```yaml
timezone: "+08:00"   # "UTC", "local", or an offset like "+08:00" / "-05:00"
default_cron: "0 0 1/5 * * *"
```

With `timezone: "+08:00"`, the example `"0 0 1/5 * * *"` fires at 01:00, 06:00,
11:00, 16:00, 21:00 **Beijing time**.

Log timestamps use this same timezone, so a line in
`~/.plan-refresher/plan-refresher.log` reads as the wall-clock time you
scheduled:

```
2026-10-08T11:00:02.778411+08:00  INFO plan_refresher::runner: ok: … plan=kimi
```

Log entries written before this was in place carry a UTC `Z` suffix instead
(`2026-10-08T03:00:02.778411Z` is the same moment).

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

## Contributing

See [`AGENTS.md`](./AGENTS.md) for the development workflow — rustfmt / clippy
setup, `scripts/check.sh`, lefthook git hooks, the CI pipeline, and how to run
the test suite.

## License

This project is licensed under the [MIT License](LICENSE).
