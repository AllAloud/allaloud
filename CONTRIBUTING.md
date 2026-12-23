# Contributing to AllAloud

Thank you for helping make independent computer access better. You do not need to know Rust to make a valuable contribution.

## Start here

- **Screen-reader users:** tell us which application, keyboard layout, command and expected announcement matter to you. A small synthetic example is better than a private document.
- **Accessibility specialists:** help reproduce focus, document navigation, announcements, settings or recovery issues using publicly shareable fixtures.
- **Developers:** read [AGENTS.md](AGENTS.md), [OpenSpec](openspec), the [roadmap](docs/allaloud/roadmap.md), and the relevant [validation notes](docs/allaloud/validation.md). Discuss substantial architectural changes in an issue before implementation.
- **Documentation and localization:** improve the instructions, terminology, keyboard examples and alt text; identify confusing or inaccessible interactions.

## Development workflow

1. Fork the repository and create a focused branch from the appropriate target revision. Check the issue and relevant OpenSpec change; do not assume a review branch is already accepted.
2. Build with the pinned Rust toolchain. Windows runtime changes need native Windows validation; portable-engine changes can also be tested on other platforms.
3. Add a regression test for the issue. Keep generated reference evidence separate from implementation changes and preserve the original notices.
4. Run the applicable gates:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --all-features -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice
   cargo test --workspace
   openspec validate --all --strict
   ```

5. Open a pull request with the observed problem, proposed fix, verification results, platform, exact revision and any limitations. Report checks that could not run instead of treating them as passed.

Do not copy proprietary JAWS code or scripts, access historical upstream lab infrastructure, or hand-edit captured evidence. Use public documentation, independently collected authorized observations and synthetic fixtures. Do not run all ignored tests blindly against a live desktop.

## Safety and privacy

Keep your established screen reader available while testing, and verify the stop/recovery path before experimenting with keyboard interception. Never collect or share passwords, raw private keystrokes, personal documents, account details, unredacted screenshots or logs. Review any diagnostic artifact locally before sharing.

For ordinary issues, use [the issue tracker](https://github.com/AllAloud/allaloud/issues). If a report contains an exploitable security issue, share only a non-sensitive description publicly; do not post private data or exploit details.

Contributions are licensed under the repository's [Apache-2.0 license](LICENSE); retain required notices for any admitted third-party material.
