# AllAloud privacy principles

AllAloud is a screen reader. It needs to read accessibility information from the applications you use in order to speak and navigate it. Local reading and speech, without an account or mandatory network access, are core design goals.

The existing local reader is based on Okur's accessibility and speech architecture: no account, telemetry, analytics or automatic upload of reading data or logs. It uses platform accessibility interfaces, installed speech voices and (on Windows) system OCR. Experimental builds are not independently certified privacy or security products.

## Local data

Settings, voice profiles, markers and diagnostic logs can be stored locally. The Windows experimental launcher uses a separate profile under `%LOCALAPPDATA%\AllAloud\experimental-settings`. Detailed diagnostics can contain screen text, window titles or keyboard information; enable them only when needed, inspect and redact them before sharing, and use synthetic examples for public reports.

## Network and future features

Basic screen reading should not depend on a cloud service. Any future optional network-connected feature must be explicitly documented, opt-in, and separate from essential local operation. See [AGENTS.md](AGENTS.md) for privacy and provenance requirements.

## Contact

For general privacy questions use the [AllAloud issue tracker](https://github.com/AllAloud/allaloud/issues), without including private information. The [original inherited privacy policy](https://github.com/AllAloud/allaloud/blob/441906e18811c320589a0016503ab18506bfb10a/PRIVACY.md) remains preserved in history.
