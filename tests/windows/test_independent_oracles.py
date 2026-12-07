import json
from pathlib import Path
import tempfile
import unittest
from independent_oracles import verify_effects

def row(name, **metrics):
    return {"name":name,"status":"passed","metrics":metrics}

class OracleTests(unittest.TestCase):
    def test_address_contradiction(self):
        p=Path(".")
        self.assertTrue(verify_effects(p,"ChromeAddress",[row("address-rapid",copied_exact=False,control_type=50004,in_document=False)]))
        self.assertFalse(verify_effects(p,"ChromeAddress",[row("address-rapid",copied_exact=True,control_type=50004,in_document=False)]))
    def test_missing_journal_never_certifies_effect(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)
            self.assertTrue(verify_effects(p,"Chess",[row("chess-move-delivered")]))
    def test_chess_duplicate_move(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)
            move=dict(event_id="i:1",kind="move",control="board",value="1:e2e4",qpc_ticks=1,qpc_frequency=10000000)
            (p/"fixture-events.jsonl").write_text(json.dumps(move)+"\n")
            self.assertFalse(verify_effects(p,"Chess",[row("chess-move-delivered")]))
            move2=dict(move,event_id="i:2")
            with (p/"fixture-events.jsonl").open("a") as f:f.write(json.dumps(move2)+"\n")
            self.assertTrue(verify_effects(p,"Chess",[row("chess-move-delivered")]))
    def test_chess_expanded_actions_and_speech(self):
        for suite, sources in (("Chess", ("notation", "board")), ("ChessHidden", ("board",))):
            with self.subTest(suite=suite), tempfile.TemporaryDirectory() as tmp:
                p = Path(tmp)
                actions = [("move", "board", "1:e2e4", 100)]
                actions += [("move-notification", source, "1:True", 101) for source in sources]
                actions += [("rewind", "board", "e2", 200), ("move", "board", "2:e2e4", 300)]
                actions += [("move-notification", source, "2:True", 301) for source in sources]
                actions += [("focus", "notation" if suite == "Chess" else "explorer", "", 400)]
                phases = [row(name) for name in (
                    "chess-move-delivered", "chess-notification-sources", "chess-move-announcement",
                    "chess-rewind-effect", "chess-repeat-delivered", "chess-repeat-announced",
                    "chess-pane-navigation")]
                def write_journal(events):
                    records = [dict(event_id=f"i:{i}", kind=kind, control=control,
                                    value=value, t_ms=ms, qpc_ticks=ms*10000,
                                    qpc_frequency=10000000)
                               for i, (kind, control, value, ms) in enumerate(events, 1)]
                    (p/"fixture-events.jsonl").write_text("".join(json.dumps(e)+"\n" for e in records))
                def write_speech(times):
                    records = [dict(kind="speak", text="White pawn e2 to e4", t_ms=ms) for ms in times]
                    (p/"speech.jsonl").write_text("".join(json.dumps(e)+"\n" for e in records))
                write_journal(actions)
                write_speech([150, 350])
                self.assertFalse(verify_effects(p, suite, phases))
                for times in ([150], [150, 151, 350], [150, 250], [50, 150, 350], [350, 351]):
                    with self.subTest(times=times):
                        write_speech(times)
                        self.assertTrue(verify_effects(p, suite, phases))
                write_speech([150])
                failed_repeat = [dict(r, status="failed") if r["name"] == "chess-repeat-announced" else r
                                 for r in phases]
                self.assertFalse(verify_effects(p, suite, failed_repeat))
                write_speech([150, 350])
                mutations = [
                    actions + [("move", "board", "3:e2e4", 500)],
                    actions + [("move", "board", "1:e2e4", 500)],
                    [e for e in actions if e[0] != "rewind"],
                    actions + [("rewind", "board", "e2", 500)],
                    [e if e[2] != "2:True" else (e[0], e[1], "1:True", e[3]) for e in actions],
                    actions + [("move-notification", "board", "2:True", 500)],
                    [e for e in actions if not (e[0] == "move-notification" and e[1] == "board" and e[2] == "2:True")],
                ]
                for i, events in enumerate(mutations):
                    with self.subTest(mutation=i):
                        write_journal(events)
                        self.assertTrue(verify_effects(p, suite, phases))
                # A genuinely interrupted run may have only a first-action
                # prefix, but it cannot certify rewind or second delivery.
                write_journal(actions[:1+len(sources)])
                write_speech([150])
                self.assertFalse(verify_effects(p, suite, phases[:3]))
                self.assertTrue(verify_effects(p, suite, phases))

    def test_emergency_order(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)
            e=dict(event_id="i:1",kind="focus",control="Beta action",value="",qpc_ticks=100,qpc_frequency=10000000)
            (p/"fixture-events.jsonl").write_text(json.dumps(e)+"\n")
            self.assertFalse(verify_effects(p,"Emergency",[row("emergency-keyboard-restored",fixture_event_id="i:1",stop_start_ticks=1,stop_completed_ticks=90)]))
            self.assertTrue(verify_effects(p,"Emergency",[row("emergency-keyboard-restored",fixture_event_id="i:1",stop_start_ticks=1,stop_completed_ticks=110)]))

    def test_settings_dynamic_focus(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            before = dict(name="Search box", control_type=50004, class_name="Edit")
            after = dict(name="Synthetic local account", control_type=50000, class_name="Button")
            for suffix, value in (("before", before), ("after", after), ("confirmed", after)):
                (p / f"settings-focus-{suffix}.json").write_text(json.dumps(value))
            spoken = dict(row("windows-settings-focus"), detail="Synthetic local account Button")
            rows = [spoken, row("windows-settings-focus-stability")]
            self.assertFalse(verify_effects(p, "Settings", rows))
            spoken["detail"] = "Some other button"
            self.assertTrue(verify_effects(p, "Settings", rows))
            spoken["detail"] = "Synthetic local account Button"
            (p / "settings-focus-confirmed.json").write_text(json.dumps(before))
            self.assertTrue(verify_effects(p, "Settings", rows))
