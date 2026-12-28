use allaloud_language_planner_probe::{marks::*, Offset, Sensitivity};
fn owner() -> Owner {
    Owner {
        session: 11,
        utterance: 2,
        output_epoch: 9,
        source_revision: 7,
        profile_generation: 3,
        manager_generation: 8,
        child_stream: 19,
        child_ordinal: 2,
    }
}
fn req(id: u32, source_utf8: usize) -> MarkRequest {
    MarkRequest {
        id,
        source_utf8,
        affinity: Affinity::Exact,
    }
}
fn offset(b: usize, s: usize, u: usize) -> Offset {
    Offset {
        utf8: b,
        scalar: s,
        utf16: u,
    }
}
#[test]
fn literal_ampersand_and_rtl_exact_original_prepared_raw_markup_coordinates() {
    let text = "A&ב";
    let m = build(
        Sensitivity::Ordinary(text),
        owner(),
        Format::XmlEscapedText,
        &[],
        &[req(1, 0), req(2, 1), req(3, 2), req(4, 4)],
    )
    .unwrap();
    assert_eq!(m.prepared(), text);
    assert_eq!(m.payload(), "A&amp;ב");
    let expected = [
        (offset(0, 0, 0), offset(0, 0, 0)),
        (offset(1, 1, 1), offset(1, 1, 1)),
        (offset(2, 2, 2), offset(6, 6, 6)),
        (offset(4, 3, 3), offset(8, 7, 7)),
    ];
    for (i, mark) in m.marks().iter().enumerate() {
        assert_eq!((mark.source, mark.payload), expected[i]);
        assert_eq!(mark.prepared, mark.source);
    }
    // Interior of an escaped entity is not a source mark.
    let mut t = Tracker::new(&m);
    assert_eq!(
        t.observe(
            owner(),
            Callback::Offset {
                unit: Unit::PayloadUtf8,
                value: 3
            }
        ),
        Err(Rejection::Unregistered)
    );
    for (i, (_, raw)) in expected.iter().enumerate() {
        let v = t
            .observe(
                owner(),
                Callback::Offset {
                    unit: Unit::PayloadUtf16,
                    value: raw.utf16,
                },
            )
            .unwrap();
        assert_eq!(v.id, (i + 1) as u32);
    }
    assert!(t.all_registered_observed());
}
#[test]
fn generated_label_does_not_implicitly_claim_source_and_affinity_is_explicit() {
    let s = "שלום";
    let edits = [Edit::Generate {
        at: 0,
        text: "Heading: ",
    }];
    assert!(matches!(
        build(
            Sensitivity::Ordinary(s),
            owner(),
            Format::PlainText,
            &edits,
            &[req(1, 0)]
        ),
        Err(MapError::AmbiguousBoundary)
    ));
    let before = MarkRequest {
        affinity: Affinity::BeforeGenerated,
        ..req(1, 0)
    };
    let after = MarkRequest {
        affinity: Affinity::AfterGenerated,
        ..req(2, 0)
    };
    let m = build(
        Sensitivity::Ordinary(s),
        owner(),
        Format::PlainText,
        &edits,
        &[before, after, req(3, s.len())],
    )
    .unwrap();
    assert_eq!(m.payload(), "Heading: שלום");
    assert_eq!(m.marks()[0].source, m.marks()[1].source);
    assert_eq!(m.marks()[0].payload.utf8, 0);
    assert_eq!(m.marks()[1].payload.utf8, 9);
    let mut t = Tracker::new(&m);
    assert_eq!(
        t.observe(
            owner(),
            Callback::Offset {
                unit: Unit::PayloadUtf8,
                value: 3
            }
        ),
        Err(Rejection::Unregistered)
    );
    assert_eq!(
        t.observe(owner(), Callback::MarkId(1)).unwrap().source.utf8,
        0
    );
    assert_eq!(
        t.observe(owner(), Callback::MarkId(2)).unwrap().source.utf8,
        0
    );
}
#[test]
fn dictionary_expansion_contraction_and_suppression_do_not_fabricate_interior_marks() {
    let s = "aNASA👍🏽end";
    let start = 1;
    let end = 5;
    let edits = [Edit::Replace {
        start,
        end,
        text: "N A S A",
    }];
    let m = build(
        Sensitivity::Ordinary(s),
        owner(),
        Format::PlainText,
        &edits,
        &[req(1, start), req(2, end), req(3, s.len())],
    )
    .unwrap();
    assert_eq!(m.prepared(), "aN A S A👍🏽end");
    assert_eq!(m.marks()[1].prepared.utf8, 8);
    assert!(matches!(
        build(
            Sensitivity::Ordinary(s),
            owner(),
            Format::PlainText,
            &edits,
            &[req(1, 3)]
        ),
        Err(MapError::InteriorOfReplacement)
    ));
    let edits = [Edit::Replace {
        start,
        end,
        text: "",
    }];
    let m = build(
        Sensitivity::Ordinary(s),
        owner(),
        Format::PlainText,
        &edits,
        &[req(1, start), req(2, end)],
    )
    .unwrap();
    assert_eq!(m.marks()[0].payload, m.marks()[1].payload);
    let mut t = Tracker::new(&m);
    assert_eq!(
        t.observe(
            owner(),
            Callback::Offset {
                unit: Unit::PayloadUtf8,
                value: 1
            }
        ),
        Err(Rejection::Ambiguous)
    );
    assert_eq!(
        t.observe(owner(), Callback::MarkId(1)).unwrap().source.utf8,
        start
    );
    assert_eq!(
        t.observe(owner(), Callback::MarkId(2)).unwrap().source.utf8,
        end
    );
}
#[test]
fn reject_invalid_cluster_boundaries_and_output_budget_and_protected_source() {
    let s = "A😀é אב";
    for invalid in [2, 3, 4, 6] {
        assert!(matches!(
            build(
                Sensitivity::Ordinary(s),
                owner(),
                Format::PlainText,
                &[],
                &[req(1, invalid)]
            ),
            Err(MapError::InvalidBoundary)
        ));
    }
    assert!(matches!(
        build(
            Sensitivity::Ordinary("abc"),
            owner(),
            Format::PlainText,
            &[
                Edit::Replace {
                    start: 0,
                    end: 2,
                    text: "x"
                },
                Edit::Generate { at: 1, text: "y" }
            ],
            &[]
        ),
        Err(MapError::OverlappingEdit)
    ));
    assert!(matches!(
        build(
            Sensitivity::Ordinary("ab\0"),
            owner(),
            Format::PlainText,
            &[],
            &[]
        ),
        Err(MapError::InvalidChar)
    ));
    assert!(matches!(
        build(Sensitivity::Protected, owner(), Format::PlainText, &[], &[]),
        Err(MapError::Redacted)
    ));
    assert!(matches!(
        build(Sensitivity::Unknown, owner(), Format::PlainText, &[], &[]),
        Err(MapError::Redacted)
    ));
    let expands = "&".repeat(3500);
    assert!(matches!(
        build(
            Sensitivity::Ordinary(&expands),
            owner(),
            Format::XmlEscapedText,
            &[],
            &[]
        ),
        Err(MapError::OutputTooLarge)
    ));
    let big = "x".repeat(4097);
    assert!(matches!(
        build(
            Sensitivity::Ordinary(&big),
            owner(),
            Format::PlainText,
            &[],
            &[]
        ),
        Err(MapError::SourceTooLarge)
    ));
}
#[test]
fn stale_duplicate_wrong_child_wrong_unit_out_of_order_and_cancelled_callbacks() {
    let m = build(
        Sensitivity::Ordinary("A😀ב"),
        owner(),
        Format::PlainText,
        &[],
        &[req(1, 0), req(2, 1), req(3, 5), req(4, 7)],
    )
    .unwrap();
    let mut t = Tracker::new(&m);
    for stale in [
        Owner {
            session: 12,
            ..owner()
        },
        Owner {
            source_revision: 8,
            ..owner()
        },
        Owner {
            profile_generation: 4,
            ..owner()
        },
        Owner {
            manager_generation: 9,
            ..owner()
        },
        Owner {
            child_stream: 20,
            ..owner()
        },
        Owner {
            child_ordinal: 3,
            ..owner()
        },
    ] {
        assert_eq!(
            t.observe(stale, Callback::MarkId(1)),
            Err(Rejection::StaleOwner)
        );
    }
    assert_eq!(
        t.observe(owner(), Callback::MarkId(2)),
        Err(Rejection::DuplicateOrOutOfOrder)
    );
    assert_eq!(t.observe(owner(), Callback::MarkId(1)).unwrap().id, 1);
    assert_eq!(
        t.observe(owner(), Callback::MarkId(1)),
        Err(Rejection::DuplicateOrOutOfOrder)
    );
    assert_eq!(t.observe(owner(), Callback::MarkId(2)).unwrap().id, 2);
    // Half of a UTF-16 surrogate pair is not a registered source mark.
    assert_eq!(
        t.observe(
            owner(),
            Callback::Offset {
                unit: Unit::PreparedUtf16,
                value: 2
            }
        ),
        Err(Rejection::Unregistered)
    );
    assert_eq!(
        t.observe(
            owner(),
            Callback::Offset {
                unit: Unit::PreparedUtf16,
                value: 3
            }
        )
        .unwrap()
        .source
        .utf8,
        5
    );
    t.cancel();
    assert_eq!(
        t.observe(owner(), Callback::MarkId(4)),
        Err(Rejection::Cancelled)
    );
    assert!(!t.all_registered_observed());
}
#[test]
fn multi_generated_labels_and_duplicate_marker_policy() {
    let edits = [
        Edit::Generate {
            at: 0,
            text: "one ",
        },
        Edit::Generate {
            at: 0,
            text: "two ",
        },
    ];
    let r = [MarkRequest {
        affinity: Affinity::AfterGenerated,
        ..req(1, 0)
    }];
    let m = build(
        Sensitivity::Ordinary("X"),
        owner(),
        Format::PlainText,
        &edits,
        &r,
    )
    .unwrap();
    assert_eq!(m.payload(), "one two X");
    assert_eq!(m.marks()[0].payload.utf8, 8);
    assert!(matches!(
        build(
            Sensitivity::Ordinary("X"),
            owner(),
            Format::PlainText,
            &[],
            &[req(1, 0), req(1, 1)]
        ),
        Err(MapError::DuplicateMark)
    ));
    assert!(matches!(
        build(
            Sensitivity::Ordinary("X"),
            owner(),
            Format::PlainText,
            &[],
            &[req(1, 1), req(2, 0)]
        ),
        Err(MapError::OutOfOrderMark)
    ));
}
