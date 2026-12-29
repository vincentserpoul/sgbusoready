# SG Bus Ready

[![CI](https://github.com/vincentserpoul/sgbusoready/actions/workflows/ci.yml/badge.svg)](https://github.com/vincentserpoul/sgbusoready/actions/workflows/ci.yml)
[![Security](https://github.com/vincentserpoul/sgbusoready/actions/workflows/security.yml/badge.svg)](https://github.com/vincentserpoul/sgbusoready/actions/workflows/security.yml)
[![License: GPL-3.0-only](https://img.shields.io/badge/License-GPL--3.0--only-blue.svg)](LICENSE)

Live Singapore bus arrivals for your saved commutes. Built with Rust and Slint, for desktop and Android.

## Install (Android)

The APK (arm64, Android 8+) is on the [releases page](https://github.com/vincentserpoul/sgbusoready/releases). To get updates too, install [Obtainium](https://obtainium.imranr.dev/) and add `https://github.com/vincentserpoul/sgbusoready`.

On first launch the app asks for an LTA DataMall account key. It is free: [request one from LTA](https://datamall.lta.gov.sg/content/datamall/en/request-for-api.html), then paste it into the app.

## How it works

There is no server. The app asks LTA DataMall directly, with your own key, every 20 seconds while a commute is active. Commutes (label, days, time window, stops) and the key are stored on the device; the key is only sent to LTA and is left out of Android backups.

## Project Structure

```text
sgbusoready/
├── crates/sgbr-core/   # Core library (LTA client, bus catalog, commutes)
├── src/                # Slint app (desktop binary + Android cdylib)
├── ui/                 # Slint markup
├── android/            # Kotlin glue and Gradle project
└── Cargo.toml          # Workspace configuration
```

## Development

### Prerequisites

- Rust, at the version pinned in `rust-toolchain.toml` (rustup installs it automatically)
- [`just`](https://github.com/casey/just)
- [`prek`](https://github.com/j178/prek) for the git hooks
- `cargo-nextest`, `cargo-deny`, `cargo-audit` and `cargo-machete` for `just ci`
- For Android: `cargo-ndk`, the Android SDK and NDK, JDK 17 or 21, and their paths in `android/.env.build`
- On Linux, `libfontconfig1-dev` and `pkg-config` for the Slint desktop build

### Common tasks

```bash
just setup    # One-time: install the git hooks
just dev      # check + clippy + test
just ci       # Everything CI runs locally
just hooks    # Run all pre-commit hooks on the whole repo
cargo run     # Run the desktop app
```

Run `just` with no arguments to list every recipe.

## Releases

Pushing a `vX.Y.Z` tag (cut with `just release X.Y.Z`) builds, signs and publishes the APK. Every Monday `.github/workflows/weekly-release.yml` updates `Cargo.lock`, checks the result and, if anything changed since the last release, tags a patch release the same way.

One-time setup, before the first tag:

1. `just android-keystore ~/sgbr-release.p12` creates the signing key. Back up the file and its password: Android only accepts updates signed with the same key.
2. In the GitHub repository, under Settings → Environments, create `release` and add two secrets: `ANDROID_KEYSTORE_BASE64` (the output of `base64 -w0 ~/sgbr-release.p12`) and `ANDROID_KEYSTORE_PASSWORD`.

## Code Quality

- Zero-warning clippy policy with pedantic lints (`[workspace.lints]` in `Cargo.toml`)
- `unsafe` is denied outside the Android JNI exports
- Pre-commit hooks enforced in CI
- cargo-audit, cargo-deny, gitleaks and Trivy on every PR and weekly

See [`SECURITY.md`](SECURITY.md) to report a vulnerability.

## License

[GPL-3.0-only](LICENSE)
