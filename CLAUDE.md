# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

SG Bus Ready shows live Singapore bus arrivals for saved commutes. The app is a Slint UI in Rust that runs on desktop and Android (Kotlin glue under `android/`). There is no backend: it polls LTA `DataMall` directly with an `AccountKey` the user enters in the app.

Design docs live in `docs/superpowers/specs/` (historical; the backend worker one is superseded). Releases are described in `README.md`.

## Build & Development Commands

Uses `just` as task runner (see `Justfile` for all recipes):

```bash
just check          # Quick compile check
just build          # Debug build
just build-release  # Release build
just test           # Run tests with nextest
just test-one NAME  # Run a single test by name
just test-doc       # Run doctests
just clippy         # Run clippy lints
just clippy-fix     # Auto-fix clippy issues
just setup          # One-time: install git hooks (prek)
just hooks          # Run all pre-commit hooks on the whole repo
just fmt            # Format with rustfmt
just fmt-check      # Check formatting
just coverage       # Code coverage with llvm-cov
just dev            # Quick local iteration: check + clippy + test
just ci             # Full CI suite: fmt-check + clippy + test + doc-check + deny + audit + machete
just live-fetch     # One stop's live arrivals from LTA (LTA_ACCOUNT_KEY in .env)
just clippy-android # Lint the Android-only code (needs android/.env.build + NDK)
just run-android    # Build, install and launch on a connected device
just release-android # Release APK (signed when SGBR_KEYSTORE is set)
just release X.Y.Z  # Bump, commit and tag; pushing the tag publishes the APK
```

## Workspace Architecture

Two workspace members:

- **`crates/sgbr-core`** — Pure Rust core library. LTA `DataMall` client, models and account key, bus catalog and stop search, the commute model and its persistence. No platform or UI code.

- **`sgbusoready`** (workspace root: `src/`, `ui/`, `build.rs`) — the Slint app. `src/main.rs` is the desktop entry point; `src/lib.rs` is shared and also built as a `cdylib` for Android. `src/android_bridge.rs` is the JNI bridge to the Kotlin code in `android/`.

`src/feed.rs` owns the one polling thread. The UI and the Android notification only read its latest responses; minutes are computed at render time.

The root manifest is itself a package, so always pass `--workspace` to cargo (the `just` recipes do).

## Lint & Code Quality Rules

Strict lint configuration in workspace `Cargo.toml`, kept identical to the `tapocam` repo:

- **`unsafe_code = "deny"`** — the only exception is the Android JNI exports, each with an `#[allow(unsafe_code, reason = "...")]`
- **`unwrap_used = "deny"`, `expect_used = "deny"`** — use proper error handling (`.ok()`, `?`, `map_err`)
- **`panic = "deny"`, `unreachable = "deny"`, `unimplemented = "deny"`**
- **`print_stdout = "deny"`, `print_stderr = "deny"`, `dbg_macro = "deny"`** — use `tracing` instead
- **`indexing_slicing = "deny"`** — use `.get()` with bounds checking
- **`float_arithmetic = "deny"`, `cast_possible_truncation = "deny"`, `cast_sign_loss = "deny"`**
- Pedantic clippy enabled across the board
- Levels marked `warn` only warn locally; `just clippy` and CI add `-D warnings`, so nothing with a warning can be merged
- `#[allow]` needs a `reason`
- Tests are relaxed: `clippy.toml` allows `unwrap`, `expect`, `panic`, `dbg`, `print`, and indexing in tests

## Toolchain

- Rust 1.100.1, pinned in `rust-toolchain.toml`; CI installs from it. Bump `rust-version` in `Cargo.toml` with it
- Edition 2024
- Android and iOS targets are listed in `rust-toolchain.toml` and installed automatically

## Pre-commit Hooks

Configured in `.pre-commit-config.yaml` (uses `prek`; run `just setup` once to install): file hygiene checks, conventional commits + gitlint (commit-msg), yamllint, taplo, typos, gitleaks, actionlint, zizmor, cargo fmt, cargo clippy. CI runs the same hooks in the `hooks` job of `ci.yml`.

## Secrets

Never commit an LTA `AccountKey` or the APK signing key, and never bake a key into the app: users enter their own. Keep `AccountKey` out of logs (its `Debug` is redacted). `account_key.json` is excluded from Android backups by name in `android/app/src/main/res/xml/`.
