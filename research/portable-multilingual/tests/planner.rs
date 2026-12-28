use allaloud_language_planner_probe::*;
use unicode_segmentation::UnicodeSegmentation;
fn profile() -> Profile<'static> {
    Profile {
        mode: Mode::Auto,
        default: Language::En,
        fallback: Some(Language::En),
        generation: 1,
        voices: [
            Some(Voice {
                provider: "synthetic",
                opaque_id: "en",
                rate: 0,
                available: true,
                offline: true,
            }),
            Some(Voice {
                provider: "synthetic",
                opaque_id: "he",
                rate: 2,
                available: true,
                offline: true,
            }),
            Some(Voice {
                provider: "synthetic",
                opaque_id: "ru",
                rate: -2,
                available: true,
                offline: true,
            }),
        ],
    }
}
fn active<'a>(
    s: &'a str,
    p: Profile<'a>,
    h: &'a [Hint],
    l: &'a [Literal],
    m: Option<Language>,
) -> Planner<'a> {
    match plan(Sensitivity::Ordinary(s), p, h, l, 7, m).unwrap() {
        Plan::Active(x) => *x,
        _ => panic!("not active"),
    }
}
fn off(s: &str, i: usize) -> Offset {
    Offset {
        utf8: i,
        scalar: s[..i].chars().count(),
        utf16: s[..i].encode_utf16().count(),
    }
}
fn all(s: &str, p: Profile<'_>) -> (Vec<Span>, Vec<Run>, usize) {
    let mut x = active(s, p, &[], &[], None);
    let mut o = Fragment::default();
    let mut spans = Vec::new();
    let mut runs = Vec::new();
    let mut count = 0;
    let mut cursor = 0;
    let bd: Vec<_> = s
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain(std::iter::once(s.len()))
        .collect();
    let mut current_spans = Vec::new();
    while x
        .next_fragment(7, p.generation, &mut o, |span| current_spans.push(span))
        .unwrap()
    {
        count += 1;
        assert!(o.runs.len() <= MAX_RUNS);
        let start = cursor;
        for span in &current_spans {
            assert_eq!(span.start, off(s, cursor));
            cursor = span.end.utf8;
            assert_eq!(span.end, off(s, cursor));
            assert!(bd.binary_search(&cursor).is_ok());
        }
        assert!(cursor - start <= MAX_FRAGMENT_BYTES);
        let mut rc = start;
        for run in &o.runs {
            assert_eq!(run.start.utf8, rc);
            rc = run.end.utf8;
            assert!(bd.binary_search(&rc).is_ok());
        }
        assert_eq!(rc, cursor);
        spans.append(&mut current_spans);
        runs.extend_from_slice(&o.runs);
    }
    assert_eq!(cursor, s.len());
    assert_eq!(x.offset(), off(s, s.len()));
    (spans, runs, count)
}
fn decode(hex: &str) -> String {
    String::from_utf8(
        hex.as_bytes()
            .chunks_exact(2)
            .map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap())
            .collect(),
    )
    .unwrap()
}
#[test]
fn frozen_300_plus_independent_18_isolated_switches() {
    let mut n = 0;
    for row in include_str!("holdout.tsv").lines() {
        let p: Vec<_> = row.split('\t').collect();
        let lang = match p[1] {
            "en" => Language::En,
            "he" => Language::He,
            "ru" => Language::Ru,
            _ => unreachable!(),
        };
        let s = decode(p[2]);
        let (spans, runs, _) = all(&s, profile());
        for at in p[3].split(',').map(|v| v.parse::<usize>().unwrap()) {
            let span = spans
                .iter()
                .find(|sp| sp.start.utf8 <= at && at < sp.end.utf8)
                .unwrap();
            assert_eq!(span.hypothesis, lang, "case {} at {}", p[0], at);
        }
        assert_eq!(runs.len(), 3, "case {}", p[0]);
        n += 1;
    }
    assert_eq!(n, 318);
}
#[test]
fn repeated_ordinary_mixed_neutral_and_alternating_fragments() {
    for s in [
        "Open the document and verify the text. ".repeat(300),
        "שלום Settings документы ".repeat(400),
        "אa".repeat(3500),
        format!("{}שלום", " ".repeat(8000)),
    ] {
        let (_, runs, fragments) = all(&s, profile());
        assert!(fragments > 1);
        if s.starts_with("Open") {
            assert!(runs.iter().all(|r| r.effective == Some(Language::En)));
        }
        if s.starts_with(' ') {
            assert!(runs.iter().all(|r| r.effective == Some(Language::He)));
        }
        println!(
            "bytes={} fragments={} runs={}",
            s.len(),
            fragments,
            runs.len()
        );
    }
}
#[test]
fn exact_graphemes_independent_expected_boundaries_and_huge_refusal() {
    for (s, expected) in [
        ("A😀é אב", vec![0, 1, 5, 8, 9, 11, 13]),
        ("שָׁלוֹם", vec![0, 6, 8, 12, 14]),
        ("👩🏽‍💻", vec![0, 15]),
        ("🇮🇱", vec![0, 8]),
        ("\r\n", vec![0, 2]),
        ("й", vec![0, 4]),
    ] {
        let actual: Vec<_> = s
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(std::iter::once(s.len()))
            .collect();
        assert_eq!(actual, expected);
        all(s, profile());
    }
    let big = format!("a{}", "\u{0301}".repeat(3000));
    let mut x = active(&big, profile(), &[], &[], None);
    let mut o = Fragment::default();
    assert_eq!(
        x.next_fragment(7, 1, &mut o, |_| {}),
        Err(Error::OversizedGrapheme {
            offset: Offset::default()
        })
    );
    assert_eq!(x.offset(), Offset::default());
    assert!(o.runs.is_empty());
    let too_big = "x".repeat(MAX_UNIT_BYTES + 1);
    assert!(matches!(
        plan(
            Sensitivity::Ordinary(&too_big),
            profile(),
            &[],
            &[],
            7,
            None
        ),
        Err(Error::UnitTooLarge)
    ));
}
#[test]
fn metadata_conflict_modes_literal_and_stale_owner() {
    let s = "hello שלום world";
    let a = "hello ".len();
    let b = a + "שלום".len();
    let hint = Hint {
        start_utf8: a,
        end_utf8: b,
        lang: Language::Ru,
        provenance: Provenance::Exact,
        revision: 7,
    };
    let hints = [hint];
    let mut out = Fragment::default();
    let mut evidence = Vec::new();
    let mut x = active(s, profile(), &hints, &[], None);
    assert!(x
        .next_fragment(7, 1, &mut out, |span| evidence.push(span))
        .unwrap());
    let he = evidence.iter().find(|sp| sp.start.utf8 == a).unwrap();
    assert_eq!(he.hypothesis, Language::He);
    assert_eq!(he.evidence, Evidence::ScriptConflict);
    let mut p = profile();
    p.mode = Mode::MetadataOnly;
    let mut x = active(s, p, &hints, &[], None);
    evidence.clear();
    x.next_fragment(7, 1, &mut out, |span| evidence.push(span))
        .unwrap();
    assert_eq!(
        evidence
            .iter()
            .find(|sp| sp.start.utf8 == a)
            .unwrap()
            .hypothesis,
        Language::Ru
    );
    let lit = [Literal {
        start_utf8: a,
        end_utf8: b,
    }];
    let mut x = active(s, profile(), &[], &lit, None);
    x.next_fragment(7, 1, &mut out, |span| evidence.push(span))
        .unwrap();
    assert!(out.runs.iter().all(|r| r.effective == Some(Language::En)));
    let mut x = active(s, profile(), &[], &[], None);
    assert_eq!(
        x.next_fragment(8, 1, &mut out, |_| {}),
        Err(Error::StaleOwner)
    );
    assert!(out.runs.is_empty());
    let bad = [Hint {
        start_utf8: a + 1,
        ..hint
    }];
    assert!(matches!(
        plan(Sensitivity::Ordinary(s), profile(), &bad, &[], 7, None),
        Err(Error::InvalidHint)
    ));
    let conflicts = [
        hint,
        Hint {
            lang: Language::He,
            ..hint
        },
    ];
    assert!(matches!(
        plan(
            Sensitivity::Ordinary(s),
            profile(),
            &conflicts,
            &[],
            7,
            None
        ),
        Err(Error::ConflictingHints)
    ));
}
#[test]
fn no_silent_route_on_missing_voice_or_protected_unknown() {
    let mut p = profile();
    p.voices[1] = None;
    let (spans, _, _) = all("שלום", p);
    assert_eq!(spans[0].hypothesis, Language::He);
    assert_eq!(spans[0].route.resolution, Resolution::Fallback);
    assert_eq!(spans[0].route.effective, Some(Language::En));
    p.fallback = None;
    let (spans, _, _) = all("שלום", p);
    assert_eq!(spans[0].route.resolution, Resolution::Unavailable);
    assert_eq!(spans[0].route.effective, None);
    assert!(matches!(
        plan(Sensitivity::Protected, p, &[], &[], 7, None),
        Ok(Plan::Redacted)
    ));
    assert!(matches!(
        plan(Sensitivity::Unknown, p, &[], &[], 7, None),
        Ok(Plan::Redacted)
    ));
    p.mode = Mode::Off;
    assert!(matches!(
        plan(Sensitivity::Ordinary("hello"), p, &[], &[], 7, None),
        Ok(Plan::Bypass)
    ));
    let (spans, _, _) = all("مرحبا", profile());
    assert!(spans.iter().all(|s| s.hypothesis == Language::Unknown));
}

#[test]
fn every_feasible_fragment_budget_preserves_routes_evidence_and_source() {
    for s in [
        "  שלום Settings документы!  ",
        " 👩🏽‍💻 שָׁלוֹם, hello й 🇮🇱",
        "  hello א    б ! a ",
    ] {
        let unit = |byte_limit, run_limit| {
            let mut x = active(s, profile(), &[], &[], None);
            let mut o = Fragment::default();
            let mut labels = Vec::new();
            let mut routes = Vec::new();
            while x
                .next_fragment_with_limits(7, 1, &mut o, byte_limit, run_limit, |span| {
                    labels.extend(std::iter::repeat_n(
                        (span.hypothesis, span.evidence, span.route),
                        span.end.utf8 - span.start.utf8,
                    ));
                })
                .unwrap()
            {
                for r in &o.runs {
                    routes.extend(std::iter::repeat_n(r.effective, r.end.utf8 - r.start.utf8));
                }
            }
            assert_eq!(x.offset().utf8, s.len());
            (labels, routes)
        };
        let max_grapheme = s.graphemes(true).map(str::len).max().unwrap();
        let expected = unit(MAX_FRAGMENT_BYTES, MAX_RUNS);
        for bytes in max_grapheme..=s.len() {
            for runs in 1..=MAX_RUNS {
                assert_eq!(unit(bytes, runs), expected);
            }
        }
    }
}
#[test]
fn frozen_edge_partitions_and_report_unsupported_distractors() {
    let mut edges = 0;
    for row in include_str!("edges.tsv").lines() {
        let (_, hex) = row.split_once('\t').unwrap();
        all(&decode(hex), profile());
        edges += 1;
    }
    assert_eq!(edges, 30);
    let (mut unsupported_same_script, mut unknown, mut n) = (0, 0, 0);
    for row in include_str!("distractors.tsv").lines() {
        let p: Vec<_> = row.split('\t').collect();
        let s = decode(p[2]);
        let (spans, _, _) = all(&s, profile());
        let assigned = p[3]
            .split(',')
            .map(|v| v.parse::<usize>().unwrap())
            .any(|at| {
                let z = spans
                    .iter()
                    .find(|sp| sp.start.utf8 <= at && at < sp.end.utf8)
                    .unwrap();
                matches!(z.hypothesis, Language::En | Language::He | Language::Ru)
            });
        if assigned {
            unsupported_same_script += 1
        } else {
            unknown += 1;
        }
        n += 1;
    }
    println!("distractors: n={n} wrongly assigned supported script={unsupported_same_script}, abstained={unknown}");
    assert_eq!(n, 50);
    assert_eq!(unknown, 10);
}
