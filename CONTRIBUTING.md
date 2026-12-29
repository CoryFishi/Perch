# Contributing to Perch

Bug fixes, features and documentation improvements are welcome. For a larger change, open an issue first so we can agree on the approach before you build it. Report vulnerabilities privately, as described in [SECURITY.md](SECURITY.md).

## Set up Windows

You need:

- Windows 11 x64
- Git
- Stable x64 Rust 1.99 or newer with the MSVC toolchain, `rustfmt` and `clippy`
- Visual Studio C++ build tools and the Windows SDK

The default checks and demo mode don't need T3 Code or Spotify. Agent work and the full Windows checks need the local T3 Code Nightly desktop app.

Fork the repository on GitHub, then run these commands in PowerShell:

```powershell
git clone https://github.com/YOUR-USERNAME/Perch.git
cd Perch
git switch -c my-change
rustc -vV
```

The `host` line should read `x86_64-pc-windows-msvc`. The first build downloads the crates pinned in `Cargo.lock`.

## Build and run

```powershell
cargo build --locked
cargo run --locked -- --demo --floating --show edit
```

Demo mode uses simulated data and leaves T3 and Windows audio alone. Without `--demo`, Perch connects to your real T3 profile, and prompts you send can incur provider charges.

For a release build, run `cargo build --release --locked`. The executable is `target\release\perch.exe`.

## Check your change

Run these before opening a pull request:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
```

The default test run skips tests marked `#[ignore]`. Those use live Windows audio, the desktop, a graphics card or T3 Code Nightly. If you change one of those areas, read [Build and verify from source](README.md#build-and-verify-from-source) and run the full Windows checks if you can. Quit Perch first. Say in the pull request which checks you ran and which you couldn't.

## Open a pull request

- Push your branch to your fork and target `main`.
- Keep each pull request to one change. Leave out unrelated refactoring and formatting.
- Add or update tests when behavior changes. Update the README or `docs` when users will notice the change.
- Include screenshots for visual changes. Use demo mode so they don't show your projects, threads or accounts.
- Explain any new dependency and commit the matching `Cargo.lock` change.
- Leave `target`, `dist` and built executables out of the commit.
- Write short commit subjects that say what changes, such as `Format chat replies like T3`.

The repository has no automated checks yet, so your local results matter. Contributions are covered by the [MIT License](LICENSE).
