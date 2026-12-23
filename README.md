<p align="center">
  <img src="assets/allaloud-mark.png" alt="AllAloud: two connected ivory and gold audio peaks forming an A-shaped waveform" width="140" height="140">
</p>

# AllAloud

**All aloud. All allowed.**

An open-source screen reader in Rust, built around familiar keyboard navigation, clear speech, and the freedom to use your computer independently.

[![License: Apache 2.0](https://img.shields.io/badge/license-Apache--2.0-211D38)](LICENSE)
[![Rust](https://img.shields.io/badge/built%20with-Rust-FFCF66)](rust-toolchain.toml)
[![Development CI](https://github.com/AllAloud/allaloud/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/AllAloud/allaloud/actions/workflows/ci.yml)

[Try the Windows evaluation build](#try-allaloud) · [Contribute](CONTRIBUTING.md) · [Roadmap](docs/allaloud/roadmap.md) · [Report an issue](https://github.com/AllAloud/allaloud/issues/new/choose)

## Why AllAloud?

Access to a computer should not depend on the cost of a screen reader or on learning an entirely new way to navigate when switching tools. AllAloud aims to make open, reliable assistive technology a practical choice for blind and low-vision people.

- **Familiar by design.** Keyboard-first workflows, including familiar JAWS-style commands, without requiring proprietary screen-reader code.
- **Local and private.** Core reading and navigation are designed to work offline with native accessibility interfaces and local speech engines.
- **Built to be accessible.** The reader's own settings, dialogs and recovery controls are part of the accessibility problem, not an afterthought.
- **Open engineering.** A shared Rust engine, platform-native adapters, reproducible tests, published specifications and independent validation.
- **Cross-platform ambition.** Consistent reading and navigation across desktop operating systems, with platform-specific behavior where it matters.

## What you can explore

The inherited Windows engine includes document and browser navigation, heading/link lists, forms, tables, focus announcements, configurable speech, keyboard layouts, and native settings dialogs. These are meaningful foundations, not a claim that every application or feature is already qualified for everyday use.

AllAloud's design puts reliable keyboard input, interruption, recovery and accessible human interaction first. Compatibility is tested with reproducible fixtures and recorded reference behavior; where a familiar behavior conflicts with accessibility or safety, we prefer a documented improvement.

## Platform status

| Platform | Status |
| --- | --- |
| Windows 10/11 (x64, ARM64) | Native experimental builds and portable evaluation workflow. Core tests and recorded replay have run; live accessibility and release qualification remain incomplete. |
| macOS (Apple Silicon) | Strategic native target. Accessibility primitives and engineering work exist, but no supported screen-reader release on the default branch. |
| Linux | Experimental native backend. Not qualified as a daily-use screen reader. |

There is no stable AllAloud release yet. Development and review branches may contain newer implementations than the default branch; they are not automatically supported or qualified builds. See [validation](docs/allaloud/validation.md), [Windows evaluation notes](docs/allaloud/windows-validation.md) and the [roadmap](docs/allaloud/roadmap.md).

## Try AllAloud

**Evaluation only. Keep your usual screen reader available and know how to stop AllAloud.** The Windows portable build is unsigned, does not have UIAccess, and is not an installer. It cannot read privileged or secure-desktop surfaces.

### Windows portable build

1. Visit the [experimental Windows Actions workflow](https://github.com/AllAloud/allaloud/actions/workflows/baseline-build.yml). If a suitable run has an unexpired artifact, choose the x64 or ARM64 package matching your Windows architecture. Artifacts may exist even if later qualification steps failed: check the run results, architecture and commit first.
2. Extract the complete archive into a local folder. Read its `QUICKSTART.txt` and verify `SHA256SUMS.txt`.
3. Run `START-ALLALOUD.cmd` to start the reader with the laptop layout and isolated experimental settings. Try Insert+T for the window title or Insert+Tab for current focus (CapsLock can substitute for Insert).
4. Use `STOP-ALLALOUD.cmd` from another window, or Ctrl+C in the reader console, to stop. Test on non-sensitive applications first.

If no artifact is available, build from source. The existing executable names (`okur.exe`, `okur-ui.exe`) are retained during the identity and packaging transition. Do not run conflicting reader instances on the same desktop.

### Build from source

Install [Rust using rustup](https://rustup.rs/) and the Windows MSVC C++ build tools. The exact toolchain is pinned in [rust-toolchain.toml](rust-toolchain.toml).

```powershell
git clone https://github.com/AllAloud/allaloud.git
cd allaloud
cargo build --locked --release --bin okur --bin okur-ui
```

To start the Windows build with an isolated profile:

```powershell
.\target\release\okur.exe run --keyboard-layout laptop --settings "$env:LOCALAPPDATA\AllAloud\experimental-settings"
```

Stop it from another PowerShell window in the repository:

```powershell
.\target\release\okur.exe quit
```

## Architecture and engineering direction

AllAloud separates reading behavior from native operating-system integration:

| Layer | Responsibility |
| --- | --- |
| [Core](crates/okur-core) | Reading and navigation semantics, keyboard commands, speech decisions and settings |
| [Model](crates/okur-model) | Shared accessibility and document representations |
| [Runtime](crates/okur-runtime) | Runtime boundaries and coordination between the engine and platform services |
| [Windows](crates/okur-windows), [Linux](crates/okur-linux) | Platform-native accessibility, events and input integration |
| [xa11y](crates/xa11y) | Vendored cross-platform accessibility bindings |
| [Lab](crates/okur-lab), [corpus](corpus) | Reproducible behavioral comparisons, fixtures and regression evidence |

Our near-term engineering priorities are safe Windows startup and shutdown, native speech and settings, real application qualification, and a solid native macOS foundation. The longer-term direction includes consistent multilingual reading, application-specific navigation and a carefully scoped extension architecture. Planned capabilities are not promised release features.

See [OpenSpec](openspec), the [architecture and feasibility notes](docs/allaloud/feasibility.md), and the [roadmap](docs/allaloud/roadmap.md).

## Help shape AllAloud

We especially welcome blind and low-vision users, accessibility testers, Rust developers, and people experienced with UI Automation, AXUIElement, AT-SPI, speech synthesis, or accessible native UI.

You can contribute without writing code: describe a broken keyboard workflow, create a small accessible test page, verify a behavior on your own system, improve documentation or translate an interface. A precise, reproducible example is enormously useful.

- [Contribution guide](CONTRIBUTING.md)
- [Open issues](https://github.com/AllAloud/allaloud/issues)
- [Development and agent guide](AGENTS.md)
- [Privacy policy](PRIVACY.md)

## Origins and attribution

AllAloud is an independent project founded on the excellent work of [Okur](https://github.com/monatis/okur), by M. Yusuf Sarıgöz and contributors. The initial import preserved the upstream history, source, corpus, license and notices at commit [50fce381](https://github.com/monatis/okur/commit/50fce3817aed72b9178d4a0a3886cf6cef727f90). The [historical upstream README](https://github.com/AllAloud/allaloud/blob/441906e18811c320589a0016503ab18506bfb10a/README.md#upstream-documentation-okur) remains available for reference; its historical figures are not AllAloud release claims.

We retain upstream attribution while pursuing AllAloud's own product direction, specifications and independent qualification. JAWS is a trademark of its respective owner; AllAloud is not affiliated with or endorsed by Freedom Scientific or Vispero. No proprietary JAWS source, scripts or binaries are part of the implementation.

## License

[Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for upstream and third-party attribution. Vendored xa11y retains its [MIT license](crates/xa11y/LICENSE).
