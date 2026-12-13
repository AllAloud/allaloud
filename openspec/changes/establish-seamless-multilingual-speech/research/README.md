# W0-ML-RESEARCH — review candidate 1, 2026-12-13

Disposition: conditional architecture recommendation; HOLD production integration and final empirical qualification. Use existing W2 owner, script-first recognition with exact metadata and uncertainty, immutable per-language preferences, and exact native voice routing. First falsify scoped SAPI markup; if exact voice identity or safety cannot be proven, evaluate serialized native children under the same owner. Do not create a second scheduler. The first Israeli closed alpha requires all P0 evidence, independently of engineering preview.

Read implementation.md, comparison.md, recognition.md, providers.md, policy.md, qualification.md, handoff.md and sources.md. cases.json is original human-reviewable labeled synthetic text, goldens.jsonl generated exact scalar/UTF8/UTF16 coordinates. evaluate.py is research-only Python, not production code. 98 cases, 97 processed, 263/263 supported lexical spans and 50/50 internal single-word spans; eight unsupported spans misrouted to supported languages. Actual voices, audio, hardware comparator, contextual models and user tests NOT RUN. No final ML acceptance.

Source checkpoint eafdf3e1e7b9ba831b35082feabf82e8d0b8bdc7 verified remote and clean before edits. Read-only integration snapshots b2c396ce5580e985c3f9838bcc6f05278f04c4d0 and 92a84775b1520a6717595aab56df48df393c37a2 verified remote. No merge. Issue 6 comment 7665453614: native save and distinct restart not accepted. No confidential strategy included. No installations, purchases, model downloads or Mac/VM access. Numeric targets in qualification.md are proposals only, to be calibrated before D0 approval.

Reproduce in research directory: python3 evaluate.py (verifies fixture/outputs, timing varies); sha256sum -c SHA256SUMS. The first recorded result is baseline-result.json. No heavyweight build needed or run. See handoff for remaining work.

Render an individual fixture with python3 make_fixture.py HE01 --mode plain (or text, exact, inherited, conflict). Output to stdout; protected fixtures deliberately rejected. HTML metadata variants are synthetic manipulations, not independent policy goldens.
