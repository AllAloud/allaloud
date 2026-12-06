#!/usr/bin/env python3
"""Classify native pilot evidence without mistaking skipped checks for passes."""
import json
import sys
from pathlib import Path


def records(path):
    if not path.exists():
        return None
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def event_status(rows, event, field="passed"):
    if rows is None:
        return "NOT RUN"
    if any(row.get("status") == "permission-blocked" for row in rows):
        return "BLOCKED"
    if any(row.get("event") == "preflight" and row.get("accessibility") is False
           for row in rows):
        return "BLOCKED"
    matches = [row for row in rows if row.get("event") == event]
    if not matches:
        return "FAIL"
    result = matches[-1].get(field)
    if result is True or result == "PASS":
        return "PASS"
    if result in ("UNSUPPORTED", "BLOCKED"):
        return result
    return "FAIL"


def fixture_status(rows):
    status = event_status(rows, "acceptance")
    if status != "PASS":
        return status
    acceptance = next(row for row in reversed(rows) if row.get("event") == "acceptance")
    if acceptance.get("privacy_violation") is not False:
        return "FAIL"
    for event in ("focus_leases", "fixture_action_observed", "fixture_action_journal"):
        if event_status(rows, event) != "PASS":
            return "FAIL"
    if not any(row.get("event") == "window_walk" and row.get("passed") is True
               for row in rows):
        return "FAIL"
    if not any(row.get("event") == "fixture_action_receipt"
               and row.get("dispatched") is True and row.get("accepted") is True
               for row in rows):
        return "FAIL"
    unicode = [row for row in rows if row.get("event") == "unicode_selection"]
    if not unicode or not all(unicode[-1].get(key) is True for key in ("emoji", "rtl")):
        return "FAIL"
    if event_status(rows, "large_document", "full_context_rejected") != "PASS":
        return "FAIL"
    return "PASS"


def tap_status(rows):
    status = event_status(rows, "tap_smoke")
    if status != "PASS":
        return status
    event = next(row for row in reversed(rows) if row.get("event") == "tap_smoke")
    return "PASS" if event.get("listen_only") is True and event.get("input_examined") is False else "FAIL"


def voice_status(rows):
    status = event_status(rows, "speech_acceptance")
    if status != "PASS":
        return status
    choices = [row for row in rows if row.get("event") == "explicit_voice_selected"]
    if not choices:
        return "FAIL"
    if choices[-1].get("status") == "BLOCKED":
        return "BLOCKED"
    return "PASS" if isinstance(choices[-1].get("id"), str) and choices[-1]["id"] else "FAIL"


def controls_status(rows):
    status = event_status(rows, "native_controls_acceptance")
    if status != "PASS":
        return status
    return "PASS" if all(event_status(rows, event) == "PASS" for event in (
        "native_pause", "native_resume", "native_mark_recovery"
    )) else "FAIL"


def recovery_status(rows):
    status = event_status(rows, "provider_restart")
    if status != "PASS":
        return status
    return "PASS" if all(event_status(rows, event) == "PASS" for event in (
        "guarded_capture_denial", "recovery_first_lease", "recovery_old_lease_retired",
        "recovery_process_exit", "recovery_new_lease", "shared_focus_scope"
    )) else "FAIL"


def typed_focus_status(rows):
    status = event_status(rows, "typed_fixture_ingress")
    if status != "PASS":
        return status
    event = next(row for row in reversed(rows) if row.get("event") == "typed_fixture_ingress")
    return "PASS" if (
        event.get("roles") == 2
        and all(event.get(key) is True for key in
                ("duplicate_rejected", "native_owner", "speech_disabled"))
        and event_status(rows, "typed_fixture_switch_journal") == "PASS"
    ) else "FAIL"


def scalar_query_status(rows):
    status = event_status(rows, "typed_fixture_scalar_queries")
    if status != "PASS":
        return status
    evidence = next(row for row in reversed(rows)
                    if row.get("event") == "typed_fixture_scalar_queries")
    return "PASS" if (
        evidence.get("scopes") == 2 and evidence.get("queries") == 4
        and evidence.get("cancelled_before_dispatch") == 2
        and evidence.get("reservations_drained") is True
        and typed_focus_status(rows) == "PASS"
    ) else "FAIL"


def document_range_status(rows):
    status = event_status(rows, "doc_p01_range_probe", "status")
    if status != "PASS":
        return status
    event = next(row for row in reversed(rows) if row.get("event") == "doc_p01_range_probe")
    return "PASS" if (
        event.get("extent_utf16") == 1100000
        and all(event.get(key) is True for key in
                ("split_rejected", "oversize_rejected", "cancelled_before_acquisition"))
        and event.get("full_coverage") is False
        and event.get("revision_pinned") is False
        and event_status(rows, "doc_p01_child_probe") == "PASS"
        and event_status(rows, "doc_p01_full_page_probe") == "PASS"
        and event_status(rows, "doc_p01_same_length_revision_limit") == "PASS"
        and any(row.get("event") == "doc_p01_full_page_probe"
                and row.get("pages") == 3 and row.get("units_per_page") == 4096
                and row.get("cancelled_after_native_return") is True for row in rows)
        and any(row.get("event") == "doc_p01_same_length_revision_limit"
                and row.get("revision_authority") is False
                and all(row.get(key) is True for key in
                        ("journal", "same_extent", "same_focus", "changed_content"))
                for row in rows)
    ) else "FAIL"


def document_field_coverage_status(rows):
    status = event_status(rows, "doc_p01_full_field_coverage")
    if status != "PASS":
        return status
    evidence = next(row for row in reversed(rows)
                    if row.get("event") == "doc_p01_full_field_coverage")
    return "PASS" if (
        evidence.get("utf16_units") == 1100000
        and evidence.get("utf8_bytes") == 1100005
        and isinstance(evidence.get("pages"), int)
        and evidence["pages"] >= 269
        and evidence.get("surrogate_resliced") is True
        and evidence.get("revision_pinned") is False
    ) else "FAIL"


def direct_native_bytes_status(rows):
    status = event_status(rows, "doc_p01_direct_native_bytes")
    if status != "PASS":
        return status
    evidence = next(row for row in reversed(rows)
                    if row.get("event") == "doc_p01_direct_native_bytes")
    return "PASS" if (
        evidence.get("utf16_scratch_bytes") == 8192
        and evidence.get("utf8_destination_bytes") == 12288
        and evidence.get("post_return_denial") is True
        and evidence.get("shared_credit") is False
    ) else "FAIL"


def document_structure_status(rows):
    status = event_status(rows, "doc_p01_structure_probe", "status")
    if status != "PASS":
        return status
    final = next(row for row in reversed(rows) if row.get("event") == "doc_p01_structure_probe")
    samples = [row for row in rows if row.get("event") == "doc_p01_wide_structure"]
    return "PASS" if (
        final.get("depth_edges") == 160
        and final.get("max_child_batch") == 64
        and final.get("cancelled_child_after_native_return") is True
        and final.get("wide_full_coverage") is False
        and final.get("revision_pinned") is False
        and [row.get("extent") for row in samples] == [10000, 25000, 100001]
        and all(row.get("samples") == 192
                and row.get("identity_order_verified") is True
                and row.get("parent_verified") is True
                and row.get("full_coverage") is False for row in samples)
    ) else "FAIL"


def document_structure_full_status(rows):
    status = event_status(rows, "doc_p01_structure_probe", "status")
    if status != "PASS":
        return status
    final = next(row for row in reversed(rows) if row.get("event") == "doc_p01_structure_probe")
    samples = [row for row in rows if row.get("event") == "doc_p01_wide_structure"]
    return "PASS" if (
        final.get("depth_edges") == 160
        and final.get("max_child_batch") == 64
        and final.get("cancelled_child_after_native_return") is True
        and final.get("wide_full_coverage") is True
        and final.get("revision_pinned") is False
        and [row.get("extent") for row in samples] == [10000, 25000, 100001]
        and all(row.get("samples") == row["extent"]
                and row.get("pages") == (row["extent"] + 63) // 64
                and row.get("identity_order_verified") is True
                and row.get("parent_verified") is True
                and row.get("full_coverage") is True
                for row in samples)
    ) else "FAIL"


def summarize(directory):
    fixture = records(directory / "macos-fixture.jsonl")
    tap = records(directory / "macos-tap.jsonl")
    result = {
        "Synthetic AX fixture and observed action": fixture_status(fixture),
        "Wrapped visual-line oracle": event_status(fixture, "wrapped_line_oracle", "status"),
        "Oversized document bounded fragment": event_status(
            fixture, "large_document", "bounded_fragment_status"
        ),
        "Listen-only tap lifecycle": tap_status(tap),
        "DOC-P01 AX range capability (not document completion)": document_range_status(
            records(directory / "macos-document-ranges.jsonl")
        ),
        "DOC-P01 synthetic text field full coverage (not revision authority)": document_field_coverage_status(
            records(directory / "macos-document-ranges.jsonl")
        ),
        "DOC-P01 direct native bytes (not shared credit)": direct_native_bytes_status(
            records(directory / "macos-document-ranges.jsonl")
        ),
        "DOC-P01 wide/deep AX structural capability (sampled wide coverage)": document_structure_status(
            records(directory / "macos-document-structure.jsonl")
        ),
        "DOC-P01 complete synthetic wide/deep coverage (not revision authority)": document_structure_full_status(
            records(directory / "macos-document-structure-full.jsonl")
        ),
        "Passive C1 native focus ingress": typed_focus_status(
            records(directory / "macos-typed-focus.jsonl")
        ),
        "Native scalar query broker fixture (passive)": scalar_query_status(
            records(directory / "macos-typed-focus.jsonl")
        ),
        "Synthetic provider restart and stale lease recovery": recovery_status(
            records(directory / "macos-recovery.jsonl")
        ),
    }
    for backend, prefix in (("Objective-C", "macos"), ("Rust", "macos-rust")):
        speech = records(directory / f"{prefix}-speech.jsonl")
        controls_name = "macos-speech-controls.jsonl" if backend == "Objective-C" else "macos-rust-controls.jsonl"
        controls = records(directory / controls_name)
        result[f"{backend} speech callbacks"] = event_status(speech, "speech_acceptance")
        result[f"{backend} explicit voice selection"] = voice_status(speech)
        result[f"{backend} pause/resume/cancellation"] = controls_status(controls)
    result["Physical keyboard, acoustics, application compatibility, VoiceOver"] = "NOT RUN"
    return result


def main():
    directory = Path(sys.argv[1])
    result = summarize(directory)
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "native-evidence-status.json").write_text(
        json.dumps(result, indent=2) + "\n"
    )
    print("### Native macOS evidence (synthetic, not physical acceptance)")
    print()
    print("| Capability | Status |")
    print("| --- | --- |")
    for capability, status in result.items():
        print(f"| {capability} | {status} |")
    # The optional provider capabilities may be explicitly unsupported;
    # missing permission is a block, not a native behavioral pass.
    return int("FAIL" in result.values())


if __name__ == "__main__":
    sys.exit(main())
