# Windows validation and experimental packages

The independent AllAloud repository preserves the original Okur code and reference corpus.
The experimental Windows workflow builds on native x64 and ARM64 runners, checks PE
architecture, runs the console, packages portable test binaries and checks recorded parity.
The ARM64 job also runs the original workspace tests; x64 is covered by the existing CI.

Live checks exercise a synthetic WinForms application and local web page, using the upstream
keyboard harness and speech log. They require an interactive runner session. Failures or
missing capabilities are visible as failures, with diagnostics uploaded even on error.
The SAPI probe enumerates reader voices and renders synthetic audio via OS COM; it does
not claim to validate human-perceived audio output or the entire reader synthesis pipeline.

Packages are unsigned and have no UIAccess. They are not installers or production releases.
Use a fallback screen reader; no automatic start, elevated installation or secure desktop
access is provided. The original executable names stay in place pending baseline validation.
The experimental launch script isolates settings in LOCALAPPDATA/AllAloud.
