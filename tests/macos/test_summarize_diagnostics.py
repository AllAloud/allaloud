"""Unit tests for native evidence classification; no OS permissions needed."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "summary", Path(__file__).with_name("summarize-diagnostics.py")
)
summary = importlib.util.module_from_spec(spec)
spec.loader.exec_module(summary)


class EvidenceTests(unittest.TestCase):
    def test_missing_empty_and_blocked_are_distinct(self):
        self.assertEqual(summary.event_status(None, "tap_smoke"), "NOT RUN")
        self.assertEqual(summary.event_status([], "tap_smoke"), "FAIL")
        self.assertEqual(summary.event_status(
            [{"status": "permission-blocked"}], "tap_smoke"), "BLOCKED")
        self.assertEqual(summary.fixture_status(
            [{"event": "preflight", "accessibility": False}]), "BLOCKED")

    def test_fixture_requires_effect_and_privacy(self):
        rows = [
            {"event": "acceptance", "passed": True, "privacy_violation": False},
            {"event": "focus_leases", "passed": True},
            {"event": "window_walk", "passed": True},
            {"event": "fixture_action_receipt", "dispatched": True, "accepted": True},
            {"event": "fixture_action_observed", "passed": True},
            {"event": "fixture_action_journal", "passed": True},
            {"event": "unicode_selection", "emoji": True, "rtl": True},
            {"event": "large_document", "full_context_rejected": True,
             "bounded_fragment_status": "UNSUPPORTED"},
        ]
        self.assertEqual(summary.fixture_status(rows), "PASS")
        self.assertEqual(summary.event_status(rows, "large_document",
                         "bounded_fragment_status"), "UNSUPPORTED")
        self.assertEqual(summary.fixture_status(rows[:-1]), "FAIL")
        rows[0]["privacy_violation"] = True
        self.assertEqual(summary.fixture_status(rows), "FAIL")

    def test_speech_requires_real_control_events(self):
        rows = [{"event": "native_controls_acceptance", "passed": True}]
        self.assertEqual(summary.controls_status(rows), "FAIL")
        rows.extend({"event": event, "passed": True} for event in
                    ("native_pause", "native_resume", "native_mark_recovery"))
        self.assertEqual(summary.controls_status(rows), "PASS")
        rows = [{"event": "speech_acceptance", "passed": True},
                {"event": "explicit_voice_selected", "status": "BLOCKED"}]
        self.assertEqual(summary.voice_status(rows), "BLOCKED")

    def test_both_native_control_artifact_names(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            rows = [{"event": event, "passed": True} for event in (
                "native_controls_acceptance", "native_pause",
                "native_resume", "native_mark_recovery"
            )]
            for filename in ("macos-speech-controls.jsonl", "macos-rust-controls.jsonl"):
                (path / filename).write_text("\n".join(map(json.dumps, rows)) + "\n")
            result = summary.summarize(path)
            self.assertEqual(result["Objective-C pause/resume/cancellation"], "PASS")
            self.assertEqual(result["Rust pause/resume/cancellation"], "PASS")

    def test_restart_requires_independent_old_and_new_lease_evidence(self):
        rows = [{"event": "provider_restart", "passed": True}]
        self.assertEqual(summary.recovery_status(rows), "FAIL")
        rows.extend({"event": event, "passed": True} for event in (
            "guarded_capture_denial", "recovery_first_lease", "recovery_old_lease_retired",
            "recovery_process_exit", "recovery_new_lease", "shared_focus_scope"
        ))
        self.assertEqual(summary.recovery_status(rows), "PASS")
        self.assertEqual(summary.recovery_status(
            [row for row in rows if row["event"] != "guarded_capture_denial"]), "FAIL")
        self.assertEqual(summary.recovery_status(
            [row for row in rows if row["event"] != "shared_focus_scope"]), "FAIL")
        next(row for row in rows if row["event"] == "recovery_process_exit")["passed"] = False
        self.assertEqual(summary.recovery_status(rows), "FAIL")
        self.assertEqual(summary.recovery_status(None), "NOT RUN")

    def test_typed_focus_requires_duplicate_owner_and_independent_switch(self):
        rows = [{"event": "typed_fixture_ingress", "passed": True, "roles": 2,
                 "duplicate_rejected": True, "native_owner": True, "speech_disabled": True}]
        self.assertEqual(summary.typed_focus_status(rows), "FAIL")
        rows.append({"event": "typed_fixture_switch_journal", "passed": True})
        self.assertEqual(summary.typed_focus_status(rows), "PASS")
        rows[0]["duplicate_rejected"] = False
        self.assertEqual(summary.typed_focus_status(rows), "FAIL")
        self.assertEqual(summary.typed_focus_status(None), "NOT RUN")

    def test_scalar_query_requires_native_ingress_and_drained_reservations(self):
        rows = [{"event": "typed_fixture_ingress", "passed": True, "roles": 2,
                 "duplicate_rejected": True, "native_owner": True, "speech_disabled": True},
                {"event": "typed_fixture_switch_journal", "passed": True}]
        self.assertEqual(summary.scalar_query_status(rows), "FAIL")
        rows.append({"event": "typed_fixture_scalar_queries", "passed": True,
                     "scopes": 2, "queries": 4, "cancelled_before_dispatch": 2,
                     "reservations_drained": True})
        self.assertEqual(summary.scalar_query_status(rows), "PASS")
        rows[-1]["reservations_drained"] = False
        self.assertEqual(summary.scalar_query_status(rows), "FAIL")
        self.assertEqual(summary.scalar_query_status(None), "NOT RUN")

    def test_document_range_capability_does_not_claim_full_coverage(self):
        rows = [{"event": "doc_p01_range_probe", "status": "PASS", "extent_utf16": 1100000,
                 "split_rejected": True, "oversize_rejected": True,
                 "cancelled_before_acquisition": True, "full_coverage": False,
                 "revision_pinned": False}]
        self.assertEqual(summary.document_range_status(rows), "FAIL")
        rows.append({"event": "doc_p01_child_probe", "passed": True})
        self.assertEqual(summary.document_range_status(rows), "FAIL")
        rows.append({"event": "doc_p01_full_page_probe", "passed": True,
                     "pages": 3, "units_per_page": 4096,
                     "cancelled_after_native_return": True})
        self.assertEqual(summary.document_range_status(rows), "FAIL")
        rows.append({"event": "doc_p01_same_length_revision_limit", "passed": True,
                     "journal": True, "same_extent": True, "same_focus": True,
                     "changed_content": True, "revision_authority": False})
        self.assertEqual(summary.document_range_status(rows), "PASS")
        rows[-2]["cancelled_after_native_return"] = False
        self.assertEqual(summary.document_range_status(rows), "FAIL")
        rows[-2]["cancelled_after_native_return"] = True
        rows[0]["revision_pinned"] = True
        self.assertEqual(summary.document_range_status(rows), "FAIL")
        self.assertEqual(summary.document_range_status(
            [{"event": "doc_p01_range_probe", "status": "UNSUPPORTED"}]), "UNSUPPORTED")

    def test_document_field_coverage_requires_all_units_and_reslice(self):
        row = {"event": "doc_p01_full_field_coverage", "passed": True,
               "utf16_units": 1100000, "utf8_bytes": 1100005,
               "pages": 270, "surrogate_resliced": True,
               "revision_pinned": False}
        self.assertEqual(summary.document_field_coverage_status([row]), "PASS")
        for field, wrong in (("utf16_units", 1099999), ("utf8_bytes", 1100004),
                             ("pages", 268), ("surrogate_resliced", False),
                             ("revision_pinned", True)):
            self.assertEqual(summary.document_field_coverage_status(
                [dict(row, **{field: wrong})]), "FAIL")
        self.assertEqual(summary.document_field_coverage_status([]), "FAIL")
        self.assertEqual(summary.document_field_coverage_status(None), "NOT RUN")

    def test_wide_deep_structure_requires_independent_identity_and_order(self):
        rows = [{"event": "doc_p01_wide_structure", "extent": size,
                 "samples": 192, "identity_order_verified": True,
                 "parent_verified": True, "full_coverage": False}
                for size in (10000, 25000, 100001)]
        rows.append({"event": "doc_p01_structure_probe", "status": "PASS",
                     "depth_edges": 160, "max_child_batch": 64,
                     "cancelled_child_after_native_return": True,
                     "wide_full_coverage": False, "revision_pinned": False})
        self.assertEqual(summary.document_structure_status(rows), "PASS")
        self.assertEqual(summary.document_structure_status(rows[1:]), "FAIL")
        rows[0]["parent_verified"] = False
        self.assertEqual(summary.document_structure_status(rows), "FAIL")
        self.assertEqual(summary.document_structure_status(
            [{"event": "doc_p01_structure_probe", "status": "UNSUPPORTED"}]),
            "UNSUPPORTED")

    def test_full_structure_requires_every_child_and_page(self):
        rows = [{"event": "doc_p01_wide_structure", "extent": size,
                 "samples": size, "pages": (size + 63) // 64,
                 "identity_order_verified": True, "parent_verified": True,
                 "full_coverage": True} for size in (10000, 25000, 100001)]
        rows.append({"event": "doc_p01_structure_probe", "status": "PASS",
                     "depth_edges": 160, "max_child_batch": 64,
                     "cancelled_child_after_native_return": True,
                     "wide_full_coverage": True, "revision_pinned": False})
        self.assertEqual(summary.document_structure_full_status(rows), "PASS")
        rows[-1]["cancelled_child_after_native_return"] = False
        self.assertEqual(summary.document_structure_full_status(rows), "FAIL")
        rows[-1]["cancelled_child_after_native_return"] = True
        rows[2]["samples"] -= 1
        self.assertEqual(summary.document_structure_full_status(rows), "FAIL")
        rows[2]["samples"] += 1
        rows[2]["pages"] -= 1
        self.assertEqual(summary.document_structure_full_status(rows), "FAIL")
        rows[2]["pages"] += 1
        rows[-1]["revision_pinned"] = True
        self.assertEqual(summary.document_structure_full_status(rows), "FAIL")
        self.assertEqual(summary.document_structure_full_status(None), "NOT RUN")

    def test_direct_native_bytes_requires_exact_scratch_and_no_credit_claim(self):
        row = {"event": "doc_p01_direct_native_bytes", "passed": True,
               "utf16_scratch_bytes": 8192, "utf8_destination_bytes": 12288,
               "post_return_denial": True, "shared_credit": False}
        self.assertEqual(summary.direct_native_bytes_status([row]), "PASS")
        for field, wrong in (("utf16_scratch_bytes", 8193),
                             ("post_return_denial", False), ("shared_credit", True)):
            self.assertEqual(summary.direct_native_bytes_status([dict(row, **{field: wrong})]), "FAIL")

    def test_report_never_promotes_physical_acceptance(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            (path / "macos-tap.jsonl").write_text(json.dumps(
                {"event": "tap_smoke", "passed": True, "listen_only": True,
                 "input_examined": False}) + "\n")
            result = summary.summarize(path)
            self.assertEqual(result["Listen-only tap lifecycle"], "PASS")
            self.assertEqual(result["Synthetic AX fixture and observed action"], "NOT RUN")
            self.assertEqual(result["Physical keyboard, acoustics, application compatibility, VoiceOver"], "NOT RUN")


if __name__ == "__main__":
    unittest.main()
