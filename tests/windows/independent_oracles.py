"""Cross-check selected pass assertions against sealed independent fixture evidence.

The journal is a native application's own record, not a second reader transcript.
This is a consistency check, not a substitute for native execution or human review.
"""
from pathlib import Path
import re
from qualification_evidence import strict_json


def read_jsonl(path):
    return [strict_json(line) for line in path.read_text(encoding="utf-8-sig").splitlines() if line.strip()]


def verify_effects(root: Path, suite, rows):
    passed = {r["name"]: r for r in rows if r["status"] == "passed"}
    errors = []
    relevant = {
        "Keyboard": {"keyboard-printable-pairs", "keyboard-repeat-pairs", "keyboard-selection-effect",
                     "keyboard-selection-replacement", "keyboard-button-activation", "keyboard-disabled-skipped",
                     "keyboard-readonly-unchanged", "keyboard-shortcuts", "keyboard-reverse-tab"},
        "Chess": {"chess-move-delivered", "chess-notification-sources", "chess-pane-navigation"},
        "ChessHidden": {"chess-move-delivered", "chess-notification-sources", "chess-pane-navigation"},
        "Protected": {"protected-ordinary-before", "protected-focus", "protected-input-delivered",
                      "protected-ordinary-after", "protected-diagnostic-redaction"},
        "Console": {"console-input-delivered", "console-independent-output"},
        "Emergency": {"emergency-keyboard-restored"},
        "Notification": {"uia-notification-delivered", "notification-independent-repeat", "notification-repeat-announced"},
    }.get(suite, set())
    if suite in ("ChromeAddress", "EdgeAddress"):
        for name in ("address-settled", "address-rapid", "address-repeat"):
            if name in passed:
                m = passed[name].get("metrics", {})
                if not isinstance(m, dict) or m.get("copied_exact") is not True or m.get("control_type") != 50004 or m.get("in_document") is not False:
                    errors.append(name + ": actual copy/native edit evidence missing or contradictory")
    if suite == "Settings" and "windows-settings-focus" in passed:
        try:
            before = strict_json((root / "settings-focus-before.json").read_text(encoding="utf-8-sig"))
            after = strict_json((root / "settings-focus-after.json").read_text(encoding="utf-8-sig"))
            identity = lambda value: (value["name"], value["control_type"], value["class_name"])
            if (before["control_type"] is None or after["control_type"] is None or
                    not isinstance(after["name"], str) or not after["name"].strip() or
                    identity(before) == identity(after) or
                    after["name"].casefold() not in passed["windows-settings-focus"]["detail"].casefold()):
                errors.append("Settings focus speech contradicts independently observed UIA transition")
            if "windows-settings-focus-stability" in passed:
                confirmed = strict_json((root / "settings-focus-confirmed.json").read_text(encoding="utf-8-sig"))
                if identity(confirmed) != identity(after):
                    errors.append("Settings UIA focus did not remain stable across the reader command")
        except (OSError, ValueError, TypeError, KeyError, AttributeError) as exc:
            errors.append(f"Invalid or absent Settings focus evidence: {exc}")
    if not relevant.intersection(passed):
        return errors
    try:
        journal = read_jsonl(root / "fixture-events.jsonl")
        ids = [e["event_id"] for e in journal]
        if not ids or len(ids) != len(set(ids)) or any(not isinstance(i, str) or not i for i in ids):
            raise ValueError("missing or duplicate fixture event identity")
        if any(type(e["qpc_ticks"]) is not int or type(e["qpc_frequency"]) is not int or e["qpc_frequency"] <= 0 for e in journal):
            raise ValueError("invalid independent event clock")
        def matching(kind, control=None, value=None):
            return [e for e in journal if e.get("kind") == kind and (control is None or e.get("control") == control)
                    and (value is None or e.get("value") == value)]
        def require(name, condition):
            if name in passed and not condition:
                errors.append(name + ": independent fixture assertion missing or contradictory")
        if suite == "Keyboard":
            keys = [e["kind"]+":"+e["value"] for e in journal if e["kind"] in ("key-down","key-up")]
            require("keyboard-printable-pairs", keys[:4] == ["key-down:A","key-up:A","key-down:B","key-up:B"] and len(matching("text","edit","ab")) == 1)
            require("keyboard-repeat-pairs", keys[4:7] == ["key-down:C","key-down:C","key-up:C"] and len(matching("text","edit","abcc")) == 1)
            require("keyboard-selection-effect", bool(matching("selection","edit","0:4")))
            require("keyboard-selection-replacement", len(matching("text","edit","d")) == 1)
            require("keyboard-button-activation", len(matching("activation","action")) == 1)
            require("keyboard-disabled-skipped", bool(matching("focus","readonly")) and not matching("unexpected-activation","disabled"))
            require("keyboard-readonly-unchanged", not matching("unexpected-change","readonly") and not matching("unexpected-activation","disabled"))
            require("keyboard-shortcuts", [e["value"] for e in matching("shortcut","status")] == ["F8","Escape"])
            require("keyboard-reverse-tab", len(matching("focus","edit")) >= 2)
        elif suite in ("Chess","ChessHidden"):
            require("chess-move-delivered", len(matching("move","board","1:e2e4")) == 1 and len(matching("move")) == 1)
            expected = {"board","notation"} if suite == "Chess" else {"board"}
            sources = matching("move-notification",value="1:True")
            require("chess-notification-sources", len(sources) == len(expected) and {e["control"] for e in sources} == expected)
            require("chess-pane-navigation", bool(matching("focus","notation" if suite == "Chess" else "explorer")))
        elif suite == "Protected":
            require("protected-ordinary-before", len(matching("ordinary-match","ordinary","True")) == 1)
            require("protected-focus", len(matching("focus","protected")) == 1)
            require("protected-input-delivered", len(matching("protected-match","protected","True")) == 1)
            require("protected-ordinary-after", len(matching("ordinary-after-match","ordinary","True")) == 1)
            require("protected-diagnostic-redaction", not any(root.glob("speech*.jsonl")) and not any(root.glob("reader*debug*.txt"))
                    and all(e.get("value") in ("","True") for e in journal))
        elif suite == "Console":
            require("console-input-delivered", [e["value"] for e in matching("input-match","console")] == ["1:True","2:True"])
            require("console-independent-output", [e["value"] for e in matching("independent-output","console")] == ["1","2"])
        elif suite == "Emergency":
            m = passed.get("emergency-keyboard-restored", {}).get("metrics", {})
            focus = matching("focus","Beta action")
            require("emergency-keyboard-restored", len(focus) == 1 and m.get("fixture_event_id") == focus[0]["event_id"]
                    and type(m.get("stop_completed_ticks")) is int and focus[0]["qpc_ticks"] >= m["stop_completed_ticks"] >= m.get("stop_start_ticks", float("inf")))
        elif suite == "Notification":
            notifications = matching("notification","Send synthetic update","True")
            require("uia-notification-delivered", bool(notifications))
            require("notification-independent-repeat", len(notifications) == 2)
            if "notification-repeat-announced" in passed:
                speeches = read_jsonl(root / "speech.jsonl")
                count = sum(e.get("kind") == "speak" and bool(re.search(r"Synthetic\s+upload\s+completed", e.get("text",""),re.I)) for e in speeches)
                require("notification-repeat-announced", count == 2 and len(notifications) == 2)
    except (OSError, ValueError, TypeError, KeyError, AttributeError) as exc:
        errors.append(f"Invalid or absent independent fixture evidence: {exc}")
    return errors
