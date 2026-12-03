"""Normalized lab adapter contract, not a frozen C1/C2 runtime schema.

Verify exact-attempt terminal outcomes against independently identified fixture
effects. No text-equality or timestamp-only correlation, no acoustic inference.
"""
import argparse
import json
from pathlib import Path
from qualification_evidence import strict_json, SHA

IDENTITY = {"reader_sha", "run_id", "run_attempt", "architecture", "scenario_id"}
TERMINAL = {"executed", "cancelled", "invalidated", "rejected", "unknown", "failed"}
EFFECT = {"applied", "not-applied", "unknown"}
FIELDS = {"command_id", "scope_id", "scope_revision", "outcome", "action_outcome",
          "fixture_event_ids", "protected", "provider_id", "source_id"}


def validate(export, journal, identity, requirements):
    if not isinstance(export, dict) or set(export) != IDENTITY | {"schema", "commands", "speech_observations", "acoustic_status"} or export["schema"] != 1:
        return ["invalid normalized export envelope"]
    if (not isinstance(identity, dict) or set(identity) != IDENTITY
            or any(not isinstance(v, str) or not v for v in identity.values())
            or not SHA.fullmatch(identity["reader_sha"]) or identity["architecture"] not in ("x64", "arm64")):
        return ["invalid expected identity"]
    errors = []
    if any(export[k] != identity[k] for k in IDENTITY):
        errors.append("wrong build, attempt, architecture or scenario")
    ids = {}
    for e in journal:
        key = e.get("event_id") if isinstance(e, dict) else None
        if not isinstance(key, str) or not key or key in ids:
            errors.append("missing or duplicate independent event id")
        else:
            ids[key] = e
    observed = {}
    if not isinstance(export["commands"], list) or not export["commands"]:
        return errors + ["missing command terminal outcomes"]
    for cmd in export["commands"]:
        if not isinstance(cmd, dict) or set(cmd) != FIELDS:
            errors.append("invalid command shape or forbidden payload")
            continue
        cid = cmd["command_id"]
        if not isinstance(cid, str) or not cid or cid in observed:
            errors.append("missing or duplicate terminal outcome")
            continue
        observed[cid] = cmd
        if (any(not isinstance(cmd[k], str) or not cmd[k] for k in ("scope_id","provider_id","source_id","outcome","action_outcome"))
                or type(cmd["scope_revision"]) is not int or cmd["scope_revision"] < 0
                or type(cmd["protected"]) is not bool or cmd["outcome"] not in TERMINAL
                or cmd["action_outcome"] not in EFFECT):
            errors.append("invalid scope, provenance or terminal outcome")
            continue
        effects = cmd["fixture_event_ids"]
        if not isinstance(effects, list) or any(not isinstance(i, str) for i in effects):
            errors.append("invalid independent effect references")
            continue
        if len(set(effects)) != len(effects) or any(i not in ids for i in effects):
            errors.append("duplicate or unknown independent effect reference")
        if cmd["action_outcome"] == "applied" and (not effects or cmd["outcome"] != "executed"):
            errors.append("applied action lacks executed command or independent effect")
        if cmd["outcome"] in ("cancelled","invalidated","rejected") and (effects or cmd["action_outcome"] == "applied"):
            errors.append("cancelled, invalidated or rejected command claims an effect")
        if cmd["protected"] and effects and any(ids.get(i, {}).get("kind") not in ("protected-match","protected-input-match","password-match","focus") for i in effects):
            errors.append("protected command references non-redacted fixture effect")
    if not isinstance(requirements, dict) or not requirements:
        errors.append("missing independent test requirements")
    else:
        if set(observed) != set(requirements):
            errors.append("terminal command inventory disagrees with independent plan")
        for cid, want in requirements.items():
            actual = observed.get(cid)
            if not isinstance(want, dict) or not actual or not {"outcome","action_outcome","fixture_event_ids","scope_revision"} <= set(want):
                errors.append("missing or invalid planned command")
                continue
            for field, value in want.items():
                if field not in FIELDS or actual.get(field) != value:
                    errors.append(f"command {cid}: planned {field} mismatch")
    if type(export["speech_observations"]) is not int or export["speech_observations"] < 0:
        errors.append("invalid speech-history observation count")
    if export["acoustic_status"] not in ("blocked", "not-run"):
        errors.append("acoustic qualification requires separate instrument evidence")
    return errors


def main():
    parser = argparse.ArgumentParser()
    for name in ("export", "journal", "plan"):
        parser.add_argument("--"+name, type=Path, required=True)
    args = parser.parse_args()
    try:
        plan = strict_json(args.plan.read_text(encoding="utf-8-sig"))
        export = strict_json(args.export.read_text(encoding="utf-8-sig"))
        journal = [strict_json(line) for line in args.journal.read_text(encoding="utf-8-sig").splitlines() if line.strip()]
        errors = validate(export, journal, plan["identity"], plan["commands"])
    except (OSError, ValueError, TypeError, KeyError, AttributeError) as exc:
        errors = [f"invalid input evidence: {exc}"]
    print(json.dumps({"status": "failed" if errors else "passed", "errors": errors,
                      "scope": "normalized migration evidence consistency only; not native or acoustic acceptance"}, indent=2))
    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())
