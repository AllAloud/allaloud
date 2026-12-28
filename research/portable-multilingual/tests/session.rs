use allaloud_language_planner_probe::session::Error;
use allaloud_language_planner_probe::{document::Admission, owner::*, session::*, *};

fn parent() -> Parent {
    Parent {
        session: 1,
        utterance: 2,
        source_revision: 3,
        profile_generation: 4,
        output_epoch: 5,
        manager_generation: 6,
    }
}
fn profile() -> Profile<'static> {
    Profile {
        mode: Mode::Auto,
        default: Language::En,
        fallback: None,
        generation: 4,
        voices: ["en", "he", "ru"].map(|id| {
            Some(Voice {
                provider: "local",
                opaque_id: id,
                rate: 0,
                available: true,
                offline: true,
            })
        }),
    }
}
fn session() -> DocumentSession<'static> {
    DocumentSession::new(
        parent(),
        Admission::Ordinary,
        profile(),
        &[],
        &[],
        None,
        PLAN_BACKING_BYTES,
        16384,
    )
    .unwrap()
}
fn readback(v: Voice<'_>) -> VoiceReadback<'_> {
    VoiceReadback {
        provider: v.provider,
        opaque_id: v.opaque_id,
        rate: v.rate,
    }
}
fn submit(s: &mut DocumentSession<'_>, stream: u64) -> NativeChild {
    let r = s.reserve_ready(parent(), 8192, 8192).unwrap();
    s.confirm_voice(parent(), r.child, readback(r.voice))
        .unwrap();
    s.begin_submission(parent(), r.child).unwrap();
    s.bind_stream(r.child, stream).unwrap()
}
#[test]
fn end_to_end_chunked_document_has_one_owner_and_reconstructs_exactly() {
    let text = "Hello שלום мир! ".repeat(4096);
    let mut s = session();
    let mut at = 0usize;
    let mut result = String::new();
    let mut count = 0u64;
    loop {
        match s.next(parent(), |_| {}).unwrap() {
            Next::NeedInput => {
                let end = (at + 137).min(text.len());
                s.feed(
                    parent(),
                    text.as_bytes().get(at..end).unwrap(),
                    end == text.len(),
                )
                .unwrap();
                at = end;
            }
            Next::Ready { text: run_text, .. } => {
                let expected = run_text.to_owned();
                count += 1;
                let n = submit(&mut s, count);
                assert_eq!(s.reserved_text(n.child).unwrap(), expected);
                assert_eq!(s.next(parent(), |_| {}), Err(Error::Busy));
                assert_eq!(s.feed(parent(), b"unexpected", false), Err(Error::Busy));
                s.observe(n, Signal::Started).unwrap();
                let signals = if count.is_multiple_of(2) {
                    [
                        Signal::BackingReleased,
                        Signal::Terminal(Terminal::Finished),
                    ]
                } else {
                    [
                        Signal::Terminal(Terminal::Finished),
                        Signal::BackingReleased,
                    ]
                };
                let prior = s.completed_prefix();
                assert_eq!(s.observe(n, signals[0]).unwrap(), None);
                assert_eq!(s.completed_prefix(), prior);
                assert_eq!(s.retained_child_bytes(), 8192);
                assert!(s.observe(n, signals[1]).unwrap().is_some());
                assert_eq!(s.retained_child_bytes(), 0);
                result.push_str(&expected);
                assert_eq!(s.completed_prefix().utf8, result.len());
            }
            Next::Complete => break,
        }
    }
    assert_eq!(result, text);
    assert_eq!(s.state(), LeaseState::Complete);
    assert_eq!(s.completed_prefix().scalar, text.chars().count());
    assert_eq!(s.completed_prefix().utf16, text.encode_utf16().count());
    assert!(count > 10000);
    println!("{} bytes, {count} serial children", text.len());
}
#[test]
fn admission_off_protected_unknown_and_accounting() {
    for admission in [Admission::Protected, Admission::Unknown] {
        assert!(matches!(
            DocumentSession::new(
                parent(),
                admission,
                profile(),
                &[],
                &[],
                None,
                PLAN_BACKING_BYTES,
                100
            ),
            Err(Error::Planner(_))
        ));
    }
    assert!(matches!(
        DocumentSession::new(
            parent(),
            Admission::Ordinary,
            Profile {
                mode: Mode::Off,
                ..profile()
            },
            &[],
            &[],
            None,
            PLAN_BACKING_BYTES,
            100
        ),
        Err(Error::Planner(_))
    ));
    assert!(matches!(
        DocumentSession::new(
            parent(),
            Admission::Ordinary,
            profile(),
            &[],
            &[],
            None,
            PLAN_BACKING_BYTES - 1,
            100
        ),
        Err(Error::PlanCredit)
    ));
}
#[test]
fn stale_current_owner_cannot_reserve_confirm_or_dispatch() {
    let mut s = session();
    let stale = Parent {
        output_epoch: 9,
        ..parent()
    };
    assert_eq!(s.feed(stale, b"bad", true), Err(Error::StaleParent));
    s.feed(parent(), b"hello", true).unwrap();
    assert!(matches!(
        s.next(parent(), |_| {}).unwrap(),
        Next::Ready { .. }
    ));
    assert_eq!(s.reserve_ready(stale, 8192, 8192), Err(Error::StaleParent));
    assert_eq!(
        s.reserve_ready(parent(), 8192, 8191),
        Err(Error::Lease(
            allaloud_language_planner_probe::owner::Error::ChargeExceeded
        ))
    );
    let r = s.reserve_ready(parent(), 8192, 8192).unwrap();
    assert_eq!(
        s.confirm_voice(stale, r.child, readback(r.voice)),
        Err(Error::StaleParent)
    );
    s.confirm_voice(parent(), r.child, readback(r.voice))
        .unwrap();
    assert_eq!(s.begin_submission(stale, r.child), Err(Error::StaleParent));
    s.cancel(parent()).unwrap();
    assert!(s.reserved_text(r.child).is_err());
    assert_eq!(s.retained_child_bytes(), 8192);
    s.release_unsubmitted(r.child).unwrap();
    assert_eq!(s.retained_child_bytes(), 0);
    assert_eq!(s.state(), LeaseState::Retired);
}
#[test]
fn missing_started_is_fault_not_success_and_uncertain_native_call_holds_credit() {
    let mut s = session();
    s.feed(parent(), b"hello", true).unwrap();
    assert!(matches!(
        s.next(parent(), |_| {}).unwrap(),
        Next::Ready { .. }
    ));
    let n = submit(&mut s, 1);
    s.observe(n, Signal::Terminal(Terminal::Finished)).unwrap();
    let receipt = s.observe(n, Signal::BackingReleased).unwrap().unwrap();
    assert!(!receipt.started_callback);
    assert_eq!(s.state(), LeaseState::Faulted);
    assert_eq!(s.completed_prefix(), Offset::default());
    assert!(s.next(parent(), |_| {}).is_err());

    let mut s = session();
    s.feed(parent(), b"hello", true).unwrap();
    s.next(parent(), |_| {}).unwrap();
    let r = s.reserve_ready(parent(), 8192, 8192).unwrap();
    s.confirm_voice(parent(), r.child, readback(r.voice))
        .unwrap();
    s.begin_submission(parent(), r.child).unwrap();
    s.uncertain_submission(r.child).unwrap();
    assert!(s.next(parent(), |_| {}).is_err());
    assert!(s.release_unsubmitted(r.child).is_err());
    assert_eq!(s.retained_child_bytes(), 8192);
    s.confirm_owned_process_terminated(parent(), r.child)
        .unwrap();
    assert_eq!(s.retained_child_bytes(), 0);
    assert_eq!(s.state(), LeaseState::Faulted);
}
#[test]
fn missing_local_voice_does_not_skip_run_and_cancel_retains_active_credit() {
    let mut s = DocumentSession::new(
        parent(),
        Admission::Ordinary,
        Profile {
            voices: [profile().voices.first().copied().flatten(), None, None],
            ..profile()
        },
        &[],
        &[],
        None,
        PLAN_BACKING_BYTES,
        16384,
    )
    .unwrap();
    s.feed(parent(), "שלום".as_bytes(), true).unwrap();
    assert!(matches!(
        s.next(parent(), |_| {}).unwrap(),
        Next::Ready { .. }
    ));
    assert_eq!(
        s.reserve_ready(parent(), 8192, 8192),
        Err(Error::Lease(
            allaloud_language_planner_probe::owner::Error::VoiceUnavailable
        ))
    );
    assert_eq!(s.completed_prefix(), Offset::default());
    s.cancel(parent()).unwrap();

    let mut s = session();
    s.feed(parent(), "hello שלום".as_bytes(), true).unwrap();
    s.next(parent(), |_| {}).unwrap();
    let n = submit(&mut s, 3);
    s.observe(n, Signal::Started).unwrap();
    s.cancel(parent()).unwrap();
    assert_eq!(s.retained_child_bytes(), 8192);
    assert!(s.next(parent(), |_| {}).is_err());
    s.observe(n, Signal::Terminal(Terminal::Cancelled)).unwrap();
    assert_eq!(s.retained_child_bytes(), 8192);
    s.observe(n, Signal::BackingReleased).unwrap();
    assert_eq!(s.state(), LeaseState::Retired);
    assert_eq!(s.completed_prefix(), Offset::default());
}

#[test]
fn prepare_payload_before_native_stream_and_bind_exact_child_marks() {
    use allaloud_language_planner_probe::marks::{
        Affinity, Callback, Format, MarkRequest, Tracker,
    };
    let mut s = session();
    s.feed(parent(), b"A&B", true).unwrap();
    s.next(parent(), |_| {}).unwrap();
    let r = s.reserve_ready(parent(), 8192, 8192).unwrap();
    let requests = [MarkRequest {
        id: 1,
        source_utf8: 2,
        affinity: Affinity::Exact,
    }];
    let pending = s
        .prepare_mapping(parent(), r.child, Format::XmlEscapedText, &[], &requests)
        .unwrap();
    assert_eq!(pending.payload(), "A&amp;B");
    assert_eq!(pending.prepared(), "A&B");

    let wrong = s
        .prepare_mapping(parent(), r.child, Format::XmlEscapedText, &[], &requests)
        .unwrap();
    assert!(wrong
        .bind(NativeChild {
            child: Child {
                ordinal: 9,
                ..r.child
            },
            stream: 10
        })
        .is_err());

    s.confirm_voice(parent(), r.child, readback(r.voice))
        .unwrap();
    s.begin_submission(parent(), r.child).unwrap();
    let n = s.bind_stream(r.child, 10).unwrap();
    let map = pending.bind(n).unwrap();
    assert_eq!(map.owner().child_stream, 10);
    let mut tracker = Tracker::new(&map);
    assert!(s
        .observe_mark(parent(), n, &mut tracker, Callback::MarkId(1))
        .is_err());
    s.observe(n, Signal::Started).unwrap();
    let progress = s
        .observe_mark(parent(), n, &mut tracker, Callback::MarkId(1))
        .unwrap();
    assert_eq!(progress.source.utf8, 2);
    assert!(s
        .observe_mark(parent(), n, &mut tracker, Callback::MarkId(1))
        .is_err());
    s.cancel(parent()).unwrap();
    s.observe(n, Signal::Terminal(Terminal::Cancelled)).unwrap();
    s.observe(n, Signal::BackingReleased).unwrap();
    assert!(s.reserved_text(n.child).is_err());
}
