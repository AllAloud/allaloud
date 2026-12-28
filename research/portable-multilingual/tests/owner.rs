use allaloud_language_planner_probe::owner::Error;
use allaloud_language_planner_probe::{document::*, marks, owner::*, *};
fn profile() -> Profile<'static> {
    Profile {
        mode: Mode::Auto,
        default: Language::En,
        fallback: Some(Language::En),
        generation: 3,
        voices: [("EN-ID", 0), ("HE-ID", 2), ("RU-ID", -2)].map(|(id, rate)| {
            Some(Voice {
                provider: "local",
                opaque_id: id,
                rate,
                available: true,
                offline: true,
            })
        }),
    }
}
fn parent() -> Parent {
    Parent {
        session: 12,
        utterance: 7,
        source_revision: 4,
        profile_generation: 3,
        output_epoch: 9,
        manager_generation: 6,
    }
}
fn offset(s: &str) -> Offset {
    Offset {
        utf8: s.len(),
        scalar: s.chars().count(),
        utf16: s.encode_utf16().count(),
    }
}
fn run(s: &str, lang: Language) -> Run {
    Run {
        start: Offset::default(),
        end: offset(s),
        effective: Some(lang),
    }
}
fn readback(v: Voice<'_>) -> VoiceReadback<'_> {
    VoiceReadback {
        provider: v.provider,
        opaque_id: v.opaque_id,
        rate: v.rate,
    }
}
fn start(lease: &mut SerialLease<'static>, r: Run, text: &str, stream: u64) -> NativeChild {
    let res = lease.reserve(parent(), r, text, 256, 1024).unwrap();
    lease.confirm_voice(res.child, readback(res.voice)).unwrap();
    lease.begin_submission(res.child).unwrap();
    lease.bind_stream(res.child, stream).unwrap()
}
fn map_owner(n: NativeChild) -> marks::Owner {
    let p = n.child.parent;
    marks::Owner {
        session: p.session,
        utterance: p.utterance,
        output_epoch: p.output_epoch,
        source_revision: p.source_revision,
        profile_generation: p.profile_generation,
        manager_generation: p.manager_generation,
        child_stream: n.stream,
        child_ordinal: n.child.ordinal,
    }
}
#[test]
fn serial_drained_children_never_overlap() {
    let mut l = SerialLease::new(parent(), profile(), Offset::default(), 1024).unwrap();
    let r = run("שלום ", Language::He);
    let a = start(&mut l, r, "שלום ", 100);
    let b = Run {
        start: r.end,
        end: Offset {
            utf8: r.end.utf8 + 5,
            scalar: r.end.scalar + 5,
            utf16: r.end.utf16 + 5,
        },
        effective: Some(Language::En),
    };
    assert_eq!(
        l.reserve(parent(), b, "hello", 256, 1024),
        Err(Error::ChildOutstanding)
    );
    assert_eq!(
        l.finish_source(parent(), r.end),
        Err(Error::SourceNotDrained)
    );
    assert!(!l.admits_mark(a));
    l.observe(a, Signal::Started).unwrap();
    assert!(l.admits_mark(a));
    assert_eq!(l.observe(a, Signal::Terminal(Terminal::Finished)), Ok(None));
    assert_eq!(l.retained_backing(), 256);
    assert_eq!(l.completed_prefix(), Offset::default());
    assert!(!l.admits_mark(a));
    assert_eq!(
        l.observe(a, Signal::Terminal(Terminal::Finished)),
        Err(Error::DuplicateSignal)
    );
    assert!(
        l.observe(a, Signal::BackingReleased)
            .unwrap()
            .unwrap()
            .backing_released
    );
    assert_eq!(l.completed_prefix(), r.end);
    assert_eq!(l.retained_backing(), 0);
    let n = start(&mut l, b, "hello", 101);
    l.observe(n, Signal::Started).unwrap();
    assert_eq!(l.observe(n, Signal::BackingReleased), Ok(None));
    assert_eq!(l.retained_backing(), 256);
    assert_eq!(l.observe(a, Signal::Started), Err(Error::StaleChild));
    assert!(l
        .observe(n, Signal::Terminal(Terminal::Finished))
        .unwrap()
        .is_some());
    l.finish_source(parent(), b.end).unwrap();
    assert_eq!(l.state(), LeaseState::Complete);
}
#[test]
fn invalid_source_voice_credit_and_mismatched_rate() {
    let mut l = SerialLease::new(parent(), profile(), Offset::default(), 512).unwrap();
    let r = run("hello", Language::En);
    assert_eq!(
        l.reserve(parent(), r, "hi", 200, 512),
        Err(Error::InvalidSource)
    );
    assert_eq!(
        l.reserve(parent(), r, "hello", 4, 512),
        Err(Error::ChargeExceeded)
    );
    assert_eq!(
        l.reserve(parent(), r, "hello", 513, 1024),
        Err(Error::ChargeExceeded)
    );
    assert_eq!(
        l.reserve(parent(), r, "hello", 256, 255),
        Err(Error::ChargeExceeded)
    );
    assert_eq!(
        l.reserve(
            parent(),
            Run {
                effective: None,
                ..r
            },
            "hello",
            200,
            512
        ),
        Err(Error::VoiceUnavailable)
    );
    let x = l.reserve(parent(), r, "hello", 200, 512).unwrap();
    assert_eq!(l.begin_submission(x.child), Err(Error::WrongPhase));
    assert_eq!(
        l.confirm_voice(
            x.child,
            VoiceReadback {
                rate: 1,
                ..readback(x.voice)
            }
        ),
        Err(Error::VoiceMismatch)
    );
    assert_eq!(l.state(), LeaseState::Faulted);
    assert_eq!(l.retained_backing(), 200);
    l.release_unsubmitted(x.child).unwrap();
    assert_eq!(l.retained_backing(), 0);
    assert_eq!(l.state(), LeaseState::Faulted);
    assert_eq!(
        l.reserve(parent(), r, "hello", 200, 512),
        Err(Error::NotOpen)
    );
}
#[test]
fn cancellation_at_each_phase_and_uncertain_submission_retain_charge() {
    for phase in 0..4 {
        let mut l = SerialLease::new(parent(), profile(), Offset::default(), 512).unwrap();
        let r = run("hello", Language::En);
        let x = l.reserve(parent(), r, "hello", 128, 512).unwrap();
        if phase >= 1 {
            l.confirm_voice(x.child, readback(x.voice)).unwrap();
        }
        if phase >= 2 {
            l.begin_submission(x.child).unwrap();
        }
        let n = if phase == 3 {
            Some(l.bind_stream(x.child, 100).unwrap())
        } else {
            None
        };
        if phase == 2 {
            l.uncertain_submission(x.child).unwrap();
        } else {
            l.cancel(parent()).unwrap();
        }
        assert_eq!(l.retained_backing(), 128);
        assert_eq!(
            l.reserve(parent(), r, "hello", 128, 512),
            Err(Error::NotOpen)
        );
        match n {
            Some(n) => {
                assert!(!l.admits_mark(n));
                l.observe(n, Signal::Terminal(Terminal::Cancelled)).unwrap();
                assert_eq!(l.retained_backing(), 128);
                l.observe(n, Signal::BackingReleased).unwrap();
            }
            None if phase < 2 => {
                l.release_unsubmitted(x.child).unwrap();
            }
            None => {
                assert_eq!(
                    l.release_unsubmitted(x.child),
                    Err(Error::UncertainNativeEffect)
                );
                l.confirm_owned_process_terminated(parent(), x.child)
                    .unwrap();
                assert_eq!(l.state(), LeaseState::Faulted);
            }
        }
        assert_eq!(l.retained_backing(), 0);
        assert_eq!(l.completed_prefix(), Offset::default());
        assert_ne!(l.state(), LeaseState::Open);
    }
}
#[test]
fn document_runs_and_registered_marks_in_one_parent() {
    let text = "  שלום Settings документы 👩🏽‍💻 ".repeat(1000);
    let mut d = DocumentPlanner::new(Admission::Ordinary, profile(), &[], &[], 4, None).unwrap();
    let mut l =
        SerialLease::new(parent(), profile(), Offset::default(), MAX_PARENT_BACKING).unwrap();
    let mut f = DocumentFragment::default();
    let mut at = 0;
    let mut copy = String::new();
    let mut n = 0;
    loop {
        match d.next_fragment(4, 3, &mut f, |_| {}).unwrap() {
            Status::NeedInput => {
                let bytes = 97.min(d.room()).min(text.len() - at);
                d.feed(
                    4,
                    3,
                    &text.as_bytes()[at..at + bytes],
                    at + bytes == text.len(),
                )
                .unwrap();
                at += bytes;
            }
            Status::Fragment => {
                for r in &f.runs {
                    let s = &f.text[r.start.utf8 - f.start.utf8..r.end.utf8 - f.start.utf8];
                    let res = l.reserve(parent(), *r, s, 8192, 16384).unwrap();
                    assert_eq!(
                        res.voice,
                        local_voice(profile(), r.effective.unwrap()).unwrap()
                    );
                    l.confirm_voice(res.child, readback(res.voice)).unwrap();
                    l.begin_submission(res.child).unwrap();
                    n += 1;
                    let native = l.bind_stream(res.child, n).unwrap();
                    let m = marks::build(
                        Sensitivity::Ordinary(s),
                        map_owner(native),
                        marks::Format::PlainText,
                        &[],
                        &[
                            marks::MarkRequest {
                                id: 1,
                                source_utf8: 0,
                                affinity: marks::Affinity::Exact,
                            },
                            marks::MarkRequest {
                                id: 2,
                                source_utf8: s.len(),
                                affinity: marks::Affinity::Exact,
                            },
                        ],
                    )
                    .unwrap();
                    let mut tracker = marks::Tracker::new(&m);
                    assert_eq!(
                        l.observe_mark(native, &mut tracker, marks::Callback::MarkId(1)),
                        Err(MarkError::NotAdmitted)
                    );
                    l.observe(native, Signal::Started).unwrap();
                    assert_eq!(
                        l.observe_mark(native, &mut tracker, marks::Callback::MarkId(1))
                            .unwrap()
                            .source,
                        r.start
                    );
                    assert_eq!(
                        l.observe_mark(native, &mut tracker, marks::Callback::MarkId(2))
                            .unwrap()
                            .source,
                        r.end
                    );
                    l.observe(native, Signal::Terminal(Terminal::Finished))
                        .unwrap();
                    l.observe(native, Signal::BackingReleased).unwrap();
                    copy.push_str(s);
                }
            }
            Status::Done => break,
        }
    }
    assert_eq!(copy, text);
    l.finish_source(parent(), offset(&text)).unwrap();
    assert_eq!(l.state(), LeaseState::Complete);
    println!("document bytes={} serial children={n}", text.len());
}
#[test]
fn reused_stream_from_another_utterance_and_wrong_epoch_refused() {
    let mut l = SerialLease::new(parent(), profile(), Offset::default(), 512).unwrap();
    let r = run("hello", Language::En);
    let n = start(&mut l, r, "hello", 100);
    let mut other = map_owner(n);
    other.utterance += 1;
    let m = marks::build(
        Sensitivity::Ordinary("hello"),
        other,
        marks::Format::PlainText,
        &[],
        &[marks::MarkRequest {
            id: 1,
            source_utf8: 0,
            affinity: marks::Affinity::Exact,
        }],
    )
    .unwrap();
    let mut t = marks::Tracker::new(&m);
    l.observe(n, Signal::Started).unwrap();
    assert_eq!(
        l.observe_mark(n, &mut t, marks::Callback::MarkId(1)),
        Err(MarkError::WrongMapping)
    );
    let stale = NativeChild {
        child: Child {
            parent: Parent {
                output_epoch: 10,
                ..parent()
            },
            ..n.child
        },
        ..n
    };
    assert_eq!(
        l.observe(stale, Signal::BackingReleased),
        Err(Error::StaleParent)
    );
    assert_eq!(l.retained_backing(), 256);
}
