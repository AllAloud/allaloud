use allaloud_language_planner_probe::{document::*, *};
use unicode_segmentation::UnicodeSegmentation;
fn profile() -> Profile<'static> {
    Profile {
        mode: Mode::Auto,
        default: Language::En,
        fallback: Some(Language::En),
        generation: 1,
        voices: ["en", "he", "ru"].map(|id| {
            Some(Voice {
                provider: "local-synthetic",
                opaque_id: id,
                rate: 0,
                available: true,
                offline: true,
            })
        }),
    }
}
type Label = (Language, Evidence, Route);
fn run(
    s: &str,
    width: usize,
    hints: &[Hint],
    literals: &[Literal],
) -> (Vec<Label>, Vec<Option<Language>>, usize, bool) {
    let mut r =
        DocumentPlanner::new(Admission::Ordinary, profile(), hints, literals, 7, None).unwrap();
    let mut f = DocumentFragment::default();
    let mut labels = Vec::new();
    let mut routes = Vec::new();
    let mut copy = String::new();
    let mut at = 0;
    let mut eof = false;
    let mut fragments = 0;
    let mut defaulted = false;
    loop {
        match r
            .next_fragment(7, 1, &mut f, |span| {
                labels.extend(std::iter::repeat_n(
                    (span.hypothesis, span.evidence, span.route),
                    span.end.utf8 - span.start.utf8,
                ));
            })
            .unwrap()
        {
            Status::NeedInput => {
                assert!(!eof, "stalled after EOF");
                let n = width.min(r.room()).min(s.len() - at);
                assert!(n > 0 || at == s.len(), "buffer progress");
                eof = at + n == s.len();
                r.feed(7, 1, &s.as_bytes()[at..at + n], eof).unwrap();
                at += n;
            }
            Status::Fragment => {
                fragments += 1;
                defaulted |= f.bounded_initial_default;
                assert_eq!(f.start.utf8, copy.len());
                assert!(!f.text.is_empty());
                assert!(f.text.len() <= MAX_FRAGMENT_BYTES && f.runs.len() <= MAX_RUNS);
                assert_eq!(&s[f.start.utf8..f.end.utf8], &f.text);
                copy.push_str(&f.text);
                for run in &f.runs {
                    routes.extend(std::iter::repeat_n(
                        run.effective,
                        run.end.utf8 - run.start.utf8,
                    ));
                }
                assert!(r.buffer_capacity() <= MAX_UNIT_BYTES);
            }
            Status::Done => break,
        }
    }
    assert_eq!(copy, s);
    assert_eq!(labels.len(), s.len());
    assert_eq!(routes.len(), s.len());
    assert_eq!(
        r.offset(),
        Offset {
            utf8: s.len(),
            scalar: s.chars().count(),
            utf16: s.encode_utf16().count()
        }
    );
    (labels, routes, fragments, defaulted)
}
fn single(s: &str, hints: &[Hint], literals: &[Literal]) -> (Vec<Label>, Vec<Option<Language>>) {
    let Plan::Active(mut p) = plan(
        Sensitivity::Ordinary(s),
        profile(),
        hints,
        literals,
        7,
        None,
    )
    .unwrap() else {
        unreachable!()
    };
    let mut f = Fragment::default();
    let mut labels = vec![];
    let mut routes = vec![];
    while p
        .next_fragment(7, 1, &mut f, |span| {
            labels.extend(std::iter::repeat_n(
                (span.hypothesis, span.evidence, span.route),
                span.end.utf8 - span.start.utf8,
            ))
        })
        .unwrap()
    {
        for r in &f.runs {
            routes.extend(std::iter::repeat_n(r.effective, r.end.utf8 - r.start.utf8));
        }
    }
    (labels, routes)
}
#[test]
fn every_transport_byte_split_matches_single_unit_with_rtl_and_metadata() {
    let cases = [
        "  שלום Settings документы! 👩🏽‍💻 🇮🇱 🇺🇸 \r\n ",
        "a שָׁלוֹם й 👨‍👩‍👧‍👦 !",
        "مرحبا hello שלום",
        "🇮🇱🇺🇸🇫🇷🇷🇺🇩🇪🇨🇦",
    ];
    for text in cases {
        let expected = single(text, &[], &[]);
        for width in 1..=text.len() + 1 {
            let (a, b, _, d) = run(text, width, &[], &[]);
            assert_eq!((a, b), expected);
            assert!(!d);
        }
    }
    let t = "hello שלום documents";
    let start = "hello ".len();
    let end = start + "שלום".len();
    let h = [Hint {
        start_utf8: start,
        end_utf8: end,
        lang: Language::He,
        provenance: Provenance::Exact,
        revision: 7,
    }];
    let expected = single(t, &h, &[]);
    for width in 1..=t.len() {
        let (a, b, _, _) = run(t, width, &h, &[]);
        assert_eq!((a, b), expected);
    }
}
#[test]
fn many_units_utf8_and_egc_splits_bounded_exact_reconstruction() {
    let s = "שלום Settings документы 👩🏽‍💻 é 🇮🇱\r\n".repeat(3000);
    let expected = run(&s, MAX_UNIT_BYTES, &[], &[]);
    assert!(s.len() > 100000 && expected.2 > 1);
    let boundaries: Vec<_> = s
        .grapheme_indices(true)
        .map(|(a, _)| a)
        .chain(std::iter::once(s.len()))
        .collect();
    let mut d = DocumentPlanner::new(Admission::Ordinary, profile(), &[], &[], 7, None).unwrap();
    let mut o = DocumentFragment::default();
    let mut pos = 0;
    let mut last = 0;
    loop {
        match d
            .next_fragment(7, 1, &mut o, |span| {
                assert!(boundaries.binary_search(&span.start.utf8).is_ok());
                assert!(boundaries.binary_search(&span.end.utf8).is_ok());
            })
            .unwrap()
        {
            Status::NeedInput => {
                let n = 17.min(s.len() - pos).min(d.room());
                let e = pos + n == s.len();
                d.feed(7, 1, &s.as_bytes()[pos..pos + n], e).unwrap();
                pos += n;
            }
            Status::Fragment => {
                assert_eq!(o.start.utf8, last);
                assert!(boundaries.binary_search(&o.end.utf8).is_ok());
                last = o.end.utf8;
            }
            Status::Done => break,
        }
    }
    assert_eq!(last, s.len());
    for width in [1, 3, 7, 4093, 8191, 16383] {
        let got = run(&s, width, &[], &[]);
        assert_eq!((got.0, got.1), (expected.0.clone(), expected.1.clone()));
    }
    println!("document bytes={} fragments={}", s.len(), expected.2);
}
#[test]
fn neutral_bound_explicit_and_cross_fragment_previous_route() {
    let text = format!("{}שלום", " ".repeat(MAX_UNIT_BYTES + 1));
    let (labels, routes, _, defaulted) = run(&text, 257, &[], &[]);
    assert!(defaulted);
    assert_eq!(labels[0].0, Language::Unknown);
    assert_eq!(routes[0], Some(Language::En));
    assert_eq!(routes.last(), Some(&Some(Language::He)));
    let text = format!("שלום{}Settings", " ".repeat(10000));
    let expected = single(&text, &[], &[]);
    for width in [1, 17, MAX_UNIT_BYTES] {
        let (a, b, _, d) = run(&text, width, &[], &[]);
        assert_eq!((a, b), expected);
        assert!(!d);
    }
}
#[test]
fn malformed_utf8_oversized_cluster_stale_cancelled_and_protection() {
    assert!(matches!(
        DocumentPlanner::new(Admission::Protected, profile(), &[], &[], 7, None),
        Err(DocumentError::Redacted)
    ));
    assert!(matches!(
        DocumentPlanner::new(Admission::Unknown, profile(), &[], &[], 7, None),
        Err(DocumentError::Redacted)
    ));
    let mut d = DocumentPlanner::new(Admission::Ordinary, profile(), &[], &[], 7, None).unwrap();
    let mut o = DocumentFragment::default();
    d.feed(7, 1, &[0xf0, 0x9f], false).unwrap();
    assert_eq!(d.feed(7, 1, &[], true), Err(DocumentError::InvalidUtf8));
    assert_eq!(d.feed(7, 1, b"a", false), Err(DocumentError::InvalidUtf8));
    d.feed(7, 1, &[0x98, 0x80], true).unwrap();
    assert_eq!(
        d.next_fragment(8, 1, &mut o, |_| {}),
        Err(DocumentError::StaleOwner)
    );
    assert!(o.text.is_empty());
    assert_eq!(d.next_fragment(7, 1, &mut o, |_| {}), Ok(Status::Fragment));
    assert_eq!(o.text, "😀");
    d.cancel();
    assert_eq!(d.buffered_bytes(), 0);
    assert_eq!(
        d.next_fragment(7, 1, &mut o, |_| {}),
        Err(DocumentError::Cancelled)
    );
    let huge = format!("a{}", "\u{0301}".repeat(3000));
    let mut d = DocumentPlanner::new(Admission::Ordinary, profile(), &[], &[], 7, None).unwrap();
    d.feed(7, 1, huge.as_bytes(), true).unwrap();
    assert!(matches!(
        d.next_fragment(7, 1, &mut o, |_| {}),
        Err(DocumentError::OversizedGrapheme { .. })
    ));
    assert_eq!(d.offset(), Offset::default());
    assert!(o.text.is_empty());
}
#[test]
fn future_stale_hints_and_interior_grapheme_endpoints_are_refused() {
    let text = "hello 👍🏽 שלום";
    let at = "hello ".len() + 4;
    let h = [Hint {
        start_utf8: at,
        end_utf8: text.len(),
        lang: Language::He,
        provenance: Provenance::Exact,
        revision: 7,
    }];
    let mut d = DocumentPlanner::new(Admission::Ordinary, profile(), &h, &[], 7, None).unwrap();
    let mut o = DocumentFragment::default();
    d.feed(7, 1, text.as_bytes(), true).unwrap();
    // A safe prefix may be emitted; no fragment can include the offending EGC.
    assert_eq!(d.next_fragment(7, 1, &mut o, |_| {}), Ok(Status::Fragment));
    assert_eq!(o.text, "hello ");
    assert!(matches!(
        d.next_fragment(7, 1, &mut o, |_| {}),
        Err(DocumentError::InvalidBoundary { .. })
    ));
    assert!(o.text.is_empty());
    let h = [Hint {
        start_utf8: 0,
        end_utf8: text.len() + 1,
        lang: Language::En,
        provenance: Provenance::Exact,
        revision: 7,
    }];
    let mut d = DocumentPlanner::new(Admission::Ordinary, profile(), &h, &[], 7, None).unwrap();
    d.feed(7, 1, text.as_bytes(), true).unwrap();
    assert!(matches!(
        d.next_fragment(7, 1, &mut o, |_| {}),
        Err(DocumentError::InvalidBoundary { .. })
    ));
}
