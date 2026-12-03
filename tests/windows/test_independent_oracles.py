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
