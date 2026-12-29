# Release checklist

A release is more than a successful build. Use the exact source revision you plan to distribute. Keep pass/fail results, artifact names, tested Windows version and limitations with the release notes.

## Build from the source revision

Run on Windows in the checkout, using the Rust MSVC toolchain and C++ build tools:

```powershell
cargo test --locked
cargo build --locked --release
```

The release build places the standalone binary at `target/release/Nexus.exe`. From the repository root, package it after tests have passed:

```powershell
powershell -NoProfile -File .\packaging\build.ps1
```

The packager uses the WiX toolset. The intended output under `dist/1.0.1/` is `Nexus.exe`, `Nexus-1.0.1-x64.msi`, `Nexus-1.0.1-portable-x64.zip`, `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt`, and `SHA256SUMS.txt`. The installer targets `%LOCALAPPDATA%\Programs\Crin\Nexus`; leave user settings and captures outside that directory. The portable executable and MSI are not signed unless a release signer signs them separately. If signing happens, recompute checksums from the signed artifacts.

## Verify the candidate

Follow the [Windows QA guide](QA.md) and keep test evidence for this exact revision. Test the installed app, not only the development build. Run the installer from a clean Windows account or VM, open it from Start, make a synthetic capture, close, and uninstall. Verify the PNG is still there. For the 1.0.1 installer, inspect its app-owned sign-in entry. Confirm the installed app remains paused by default. Enable automatic capture only on an isolated test account after explicit consent, check that background capture starts only when requested, and disable it again. Confirm Settings can disable startup, Start and the notification-area icon open a usable panel without creating a second worker, and Quit ends the background process. Test the native image-open action against default Paint/Photos handlers and a missing association without changing the user's file-association defaults. Uninstall removes the installed sign-in entry and shortcuts while leaving captures intact. Also test the standalone binary without a developer toolchain installed. Don't mark untested Windows, display-scale, or assistive-technology cases as passing.

## Audit third-party notices

The project license is the original copyright 2025 Crin. MIT [LICENSE](../LICENSE). Don't replace it with a generic template. The bundled Rust libraries and fonts are licensed separately. After any dependency, feature, toolchain or target change, rebuild first, then regenerate [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) by running the command below from the repository root. The generator reads the Windows dependency graph, vendored license files and font attribution metadata. Where release crates omit repository-level licenses, it fetches texts from the upstream project at the exact source commit recorded by Cargo. It also reads the Rust toolchain's standard-library copyright file (`rust-docs` component).

```powershell
powershell -NoProfile -File .\docs\generate-notices.ps1
```

Review the changed package list and any new licenses; this script inventories notices, it doesn't decide whether a new dependency is suitable for redistribution. Rebuild the app and MSI after regenerating notices so embedded and packaged copies agree.

## Cut the candidate

Package only source, intended assets and dependency notices. Exclude screenshots of a real desktop, local settings, caches, build-machine paths, credentials, and user databases. Use synthetic images for the release screenshot; crop to the app window.

Generate a SHA-256 value for each **final** distributable with PowerShell:

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath '<path to final MSI>'
Get-FileHash -Algorithm SHA256 -LiteralPath '<path to final EXE>'
```

Replace each placeholder with the actual final file. A matching hash confirms the copy matches a known build; it is not a signature or proof of publisher identity. Check signature status separately with `Get-AuthenticodeSignature`.

Release notes should say who the release is for, how to install it, where the PNGs go, what changed, the tests actually run, measurable limitations, and how to report a reproducible issue. Don't label a binary signed, tested or published before that step happens.
