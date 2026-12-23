# Handoff — initial foundation, 2026-12-02

Baseline 19be9d24. See audit.md, validation.md, feasibility.md and roadmap.md.
OpenSpec v1.13.0 initialized using official CLI; conventions inspected from
blind-base, cbvault and gigachess-rs. Historical AGENTS preserved separately.
No corpus or Rust source modifications. The first audit identified the incorrect K link-navigation test (U is correct); see validation.md. Current CI has actual failures (not all
green); use explicit `gh -R AllAloud/allaloud` because the default GH repository
can resolve to upstream. Do not access old-pc, upstream Dropbox or OpenDesk.
Local parity rerun attempted but timed out during compilation (exit 124); no local replay result. No exhaustive code review, live macOS/Office, unsafe audit,
benchmark or corpus redistribution certification completed; continue via P0
proposals. Read the findings register before selecting a task. Owner's successful
ARM64 test is a historical observation. Do not claim release readiness.

## Repository presentation — 2026-12-23

Documentation-only identity preparation on the default branch: original AllAloud vector and PNG mark, independent README and GitHub project description, contribution guidance and report templates, and AllAloud privacy guidance. Preserves upstream attribution and historical documentation; the existing executable, installer, package identity, corpus and runtime are unchanged. All 17 OpenSpec specifications/changes validated strictly; the identity migration and native qualification tasks remain open. No release or package was published.
