# Default recipe: list all available recipes
default:
    @just --list

# One-time setup after cloning: install the git hooks (pre-commit and commit-msg)
setup:
    prek install

# Run every pre-commit hook against the whole repo (same as the CI hooks job)
hooks:
    prek run --all-files

# Format all code with cargo fmt (stable; toolchain is pinned in rust-toolchain.toml)
fmt:
    cargo fmt --all

# Check formatting without applying changes
fmt-check:
    cargo fmt --all -- --check

# Run clippy on the entire workspace (same command as CI; lint levels live in Cargo.toml)
clippy:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# Run clippy and auto-fix where possible
clippy-fix:
    cargo clippy --workspace --all-targets --all-features --fix --allow-dirty --allow-staged -- -D warnings

# Build the workspace (host)
build:
    cargo build --workspace --all-targets

# Build the workspace in release mode (host)
build-release:
    cargo build --workspace --release

# Type-check that the core crate cross-compiles to the mobile targets.
# (UI/bridge crates need NDK/Xcode; wire those into the plan.)
check-android:
    cargo check -p sgbr-core --target aarch64-linux-android

check-ios:
    cargo check -p sgbr-core --target aarch64-apple-ios

# Build the Android cdylib into android/app/src/main/jniLibs (arm64-v8a).
# Sources android/.env.build for SDK/NDK/ANDROID_JAR. Uses --lib
# to skip the desktop bin, which can't link Skia's `stdout` reference on Android.
build-android:
    #!/usr/bin/env bash
    set -euo pipefail
    source android/.env.build
    cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --lib

# Lint the Android target (the host clippy skips cfg(android) code). Run via
# cargo-ndk so the NDK C toolchain (for ring/skia) is configured.
clippy-android:
    #!/usr/bin/env bash
    set -euo pipefail
    source android/.env.build
    cargo ndk -t arm64-v8a clippy --lib -- -D warnings

# Build the cdylib, assemble the debug APK, install on a connected device and launch.
run-android: build-android
    #!/usr/bin/env bash
    set -euo pipefail
    source android/.env.build
    ./android/gradlew -p android assembleDebug
    adb install -r android/app/build/outputs/apk/debug/app-debug.apk
    adb shell am start -n com.sgbuscommute/.MainActivity

# Assemble the release APK. Signed when SGBR_KEYSTORE and SGBR_KEYSTORE_PASSWORD are set.
release-android:
    #!/usr/bin/env bash
    set -euo pipefail
    [ ! -f android/.env.build ] || source android/.env.build
    cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release --locked --lib
    ./android/gradlew -p android assembleRelease

# Create the APK signing key (once). Back it up: Android only updates an app signed with the same key.
android-keystore FILE:
    keytool -genkeypair -keystore {{ FILE }} -storetype PKCS12 -alias sgbr \
        -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=SG Bus Ready"

# Fetch one stop's live arrivals (LTA_ACCOUNT_KEY in .env)
live-fetch STOP="83139":
    set -a && . ./.env && set +a && cargo run -q -p sgbr-core --example live_fetch -- {{ STOP }}

# Cut a release: bump the version, commit, and tag (push the tag to publish the APK)
release VERSION:
    #!/usr/bin/env bash
    set -euo pipefail
    V="{{ VERSION }}"; V="${V#v}"
    [[ "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid version '$V'"; exit 1; }
    [ -z "$(git status --porcelain)" ] || { echo "Working tree is not clean."; exit 1; }
    sed -i -E "0,/^version = \"[^\"]+\"$/s//version = \"$V\"/" Cargo.toml
    cargo update --workspace --quiet
    git add Cargo.toml Cargo.lock
    git commit -m "chore(release): v$V"
    git tag -a "v$V" -m "SG Bus Ready v$V"
    echo "Push it to publish: git push origin main v$V"

# Run all tests with nextest
test:
    cargo nextest run --workspace

# Run all tests with standard cargo test (includes doctests)
test-doc:
    cargo test --workspace --doc

# Run a specific test by name
test-one NAME:
    cargo nextest run --workspace -E 'test({{ NAME }})'

# Check the workspace compiles without producing binaries
check:
    cargo check --workspace --all-targets

# Generate and open documentation
doc:
    cargo doc --workspace --no-deps --open

# Check docs build without warnings (same command as CI)
doc-check:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items --quiet

# Run cargo audit for known vulnerabilities
audit:
    cargo audit

# Run cargo deny for license and advisory checks
deny:
    cargo deny check

# Detect unused dependencies
machete:
    cargo machete

# Run code coverage with llvm-cov
coverage:
    cargo llvm-cov --workspace nextest

# Run code coverage and generate an HTML report
coverage-html:
    cargo llvm-cov --workspace nextest --html
    @echo "Report at target/llvm-cov/html/index.html"

# Clean build artifacts
clean:
    cargo clean

# Run the full CI-style check suite
ci: fmt-check clippy test doc-check deny audit machete

# Check, lint, and test (quick local iteration)
dev: check clippy test

# Update dependencies
update:
    cargo update

# Show the dependency tree
tree:
    cargo tree --workspace

# Run typos checker
typos:
    typos

# Format TOML files with taplo
taplo:
    taplo format

# Install zizmor (GitHub Actions security linter) locally via cargo
zizmor-install:
    cargo install zizmor --locked

# Run zizmor against all workflow files
zizmor:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v zizmor >/dev/null 2>&1; then
        echo "zizmor is not installed. Run 'just zizmor-install' first."
        exit 1
    fi
    zizmor .github/workflows/*.yml
