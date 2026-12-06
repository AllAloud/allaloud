//! Test-only harness to be compiled in the isolated W3 review ref.
//! Uses the real bounded EventSink and an independent immutable AppKit
//! fixture. Never enables a command, output, or live document install.
use super::*;
use okur_core::semantic_contract::*;
use std::io::Read;
use std::time::{Duration, Instant};
use xa11y_macos::{ReaderAnchor, ReaderSession};

// Carbon Boolean is an unsigned byte. Only query the public security state;
// never attempt to change it. The regular W1 guard remains unchanged.
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

fn secure_input() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

fn fixture_journal_matches(path: &std::path::Path, expected: &[u8]) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut buffer = [0u8; 64];
    let Some(slice) = buffer.get_mut(..expected.len()) else {
        return false;
    };
    if file.read_exact(slice).is_err() || slice != expected {
        return false;
    }
    let mut extra = [0u8; 1];
    file.read(&mut extra).is_ok_and(|n| n == 0)
}

fn exact_fixture_units(start: usize, length: usize, text: &str) -> bool {
    let end = start.checked_add(length);
    if end.is_none_or(|n| n > 1_100_000) || text.encode_utf16().count() != length {
        return false;
    }
    let unicode = [0x0041, 0xd83d, 0xde00, 0x0065, 0x0301, 0x05d0, 0x05d1];
    text.encode_utf16().enumerate().all(|(i, unit)| {
        let pos = start + i;
        let expected = if pos < 5 {
            b"BEGIN".get(pos).map(|b| u16::from(*b))
        } else if (550000..550007).contains(&pos) {
            unicode.get(pos - 550000).copied()
        } else if pos >= 1099997 {
            b"END".get(pos - 1099997).map(|b| u16::from(*b))
        } else {
            Some(u16::from(b'x'))
        };
        expected == Some(unit)
    })
}

fn native_error(error: DocumentAdmissionError) -> ErrorCode {
    eprintln!("DOC-P01 isolated native credit rejected: {error:?}");
    match error {
        DocumentAdmissionError::Stale => ErrorCode::Stale,
        DocumentAdmissionError::Protected => ErrorCode::Protected,
        DocumentAdmissionError::WouldBlock => ErrorCode::Busy,
        DocumentAdmissionError::Unsupported => ErrorCode::Unsupported,
        DocumentAdmissionError::InvalidChunk => ErrorCode::InvalidBoundary,
    }
}

#[test]
#[ignore = "explicit independently authored native AppKit fixture only"]
fn doc_p01_ax_native_credit_fixture() -> Result<(), ErrorCode> {
    use super::macos_fixture_adapter::{acquire_fixture_range, AxPageAcceptance, FixtureRange};

    let pid = std::env::var("ALLALOUD_DOC_P01_FIXTURE_PID")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|pid| *pid > 0)
        .ok_or(ErrorCode::Stale)?;
    let directory = std::env::var_os("ALLALOUD_DOC_P01_FIXTURE_DIRECTORY")
        .map(std::path::PathBuf::from)
        .ok_or(ErrorCode::Stale)?;
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(
            r#"{{"event":"doc_p01_ax_shared_credit","status":"BLOCKED","permission":"accessibility"}}"#
        );
        return Ok(());
    }
    let witness = format!("{pid}:immutable-credit-root:1");
    let journal = directory.join("revision");
    let started = Instant::now();
    let basic = || {
        started.elapsed() < Duration::from_secs(18)
            && xa11y_macos::reader_accessibility_trusted()
            && !secure_input()
            && xa11y_macos::reader_application_matches(pid, &["org.allaloud.validation"])
            && xa11y_macos::reader_frontmost_pid() == Some(pid)
            && fixture_journal_matches(&journal, witness.as_bytes())
            && !secure_input()
    };
    let mut reader = ReaderSession::new().map_err(|_| ErrorCode::NativeFailure)?;
    let anchor: ReaderAnchor = loop {
        if started.elapsed() >= Duration::from_secs(5) {
            return Err(ErrorCode::Deadline);
        }
        if let Some(sample) = reader.snapshot_for_pid_guarded(pid, basic) {
            if !sample.password {
                if let Some(anchor) =
                    reader.verified_anchor(sample.focus_generation, sample.window_generation)
                {
                    if reader.fixture_credit_root_matches(pid, anchor, basic) {
                        break anchor;
                    }
                }
            }
        }
        reader.wait(Duration::from_millis(25));
    };
    let independent = || basic() && reader.fixture_credit_root_matches(pid, anchor, basic);
    let extent = reader
        .fixture_text_extent(pid, anchor.focus_generation, independent)
        .map_err(|_| ErrorCode::NativeFailure)?;
    if extent != 1_100_000 || !independent() {
        return Err(ErrorCode::Stale);
    }

    // One new isolated session; IDs FIRST map to this actual verified native
    // process, window, root and immutable provider witness only. They are
    // never a claim that arbitrary AX apps expose revisions.
    let (sink, _receiver) = EventSink::bounded(256, || {});
    let scope = Scope {
        session: SessionId::FIRST,
        provider: Some(ProviderInstanceId::FIRST),
        process: Some(ProcessIncarnation::FIRST),
        window: Some(WindowIncarnation::FIRST),
        root: Some(RootIncarnation::FIRST),
        document: Some(DocumentGeneration::FIRST),
        focus: Some(FocusGeneration::FIRST),
    };
    let object = ObjectRef {
        scope: ObjectScope {
            session: scope.session,
            provider: ProviderInstanceId::FIRST,
            process: ProcessIncarnation::FIRST,
            window: WindowIncarnation::FIRST,
            root: scope.root,
            generation: ObjectGeneration::FIRST,
        },
        token: ObjectToken::FIRST,
    };
    let revision = RevisionRef {
        object,
        revision: Revision::FIRST,
    };
    let context = LiveContext {
        resolved: ScopeState {
            scope,
            object: Some(object),
            revision: Some(revision),
            text_revision: None,
        },
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        editable: Fact::Known(false),
        health: ProviderHealth::Healthy,
    };
    let generation = sink.publish_live_contexts(0, &[context])?;
    let source = SourceRef {
        session: scope.session,
        provider: scope.provider,
        source: SourceId::FIRST,
    };
    sink.register_live_source(generation, source)?;
    let _owner = sink
        .native_broker()
        .register_owner(ProviderInstanceId::FIRST)?;
    let mut key = DocumentTransferKey {
        source,
        scope,
        root: revision,
        transfer: RequestId::FIRST,
        source_sequence: SourceSequence::FIRST,
    };
    let begin = |key| {
        sink.begin_document_transfer(
            DocumentBegin {
                key,
                snapshot: DocumentSnapshot::Full,
                known_nodes: None,
            },
            None,
            generation,
            sink.document_epoch().current(),
        )
        .map_err(native_error)
    };
    let mut transaction = begin(key)?;
    let mut coverage = DocumentFragmentCoverage::new(
        key,
        object,
        DocumentTextField::Text,
        FragmentCoordinate::Numeric {
            unit: OffsetUnit::Utf16,
            start: 0,
            end: 0,
        },
    )?;
    let mut sequence = Sequence::FIRST;
    let mut continuation = ContinuationId::FIRST;
    let mut requested = None;
    let mut start = 0usize;
    let mut pages = 0usize;
    let mut max_page_us = 0u128;
    let traversal = Instant::now();
    while start < extent {
        if !independent() {
            return Err(ErrorCode::Stale);
        }
        // An actual independent native observation precedes renewal of the
        // original shared context; no identity/generation refresh.
        if sink.publish_live_contexts(generation, &[context])? != generation {
            return Err(ErrorCode::Stale);
        }
        let mut end = (start + 4096).min(extent);
        // Exact independent fixture oracle: avoid splitting the surrogate.
        // No general revision or range authority is inferred from this.
        if start < 550001 && end > 550001 {
            end = 550001;
        }
        let last = end == extent;
        let next = (!last).then_some(DocumentContinuation {
            key,
            id: continuation,
            native_range: None,
        });
        let header = DocumentPageHeader {
            key,
            sequence,
            requested,
            next,
        };
        let page_start = Instant::now();
        let mut prepared = acquire_fixture_range(
            &transaction,
            header,
            FixtureRange {
                reader: &reader,
                pid,
                anchor,
                original_key: key,
                extent_utf16: extent,
                range_utf16: start..end,
                original_authority: &independent,
            },
        )
        .map_err(native_error)?;
        let retained = loop {
            match prepared.accept(&mut transaction) {
                AxPageAcceptance::Accepted(bytes) => break bytes,
                AxPageAcceptance::Rejected(error) => return Err(native_error(error)),
                AxPageAcceptance::Retry(page) => {
                    if !independent() || page_start.elapsed() >= Duration::from_millis(100) {
                        return Err(ErrorCode::Deadline);
                    }
                    prepared = page;
                    std::thread::yield_now();
                }
            }
        };
        let text = std::str::from_utf8(retained.bytes()).map_err(|_| ErrorCode::InvalidBoundary)?;
        if !exact_fixture_units(start, end - start, text) {
            return Err(ErrorCode::InvalidBoundary);
        }
        coverage.accept(
            &DocumentTextFragment {
                key,
                object,
                field: DocumentTextField::Text,
                utf8_start: coverage.utf8_end(),
                coordinate: FragmentCoordinate::Numeric {
                    unit: OffsetUnit::Utf16,
                    start: u64::try_from(start).map_err(|_| ErrorCode::InvalidBoundary)?,
                    end: u64::try_from(end).map_err(|_| ErrorCode::InvalidBoundary)?,
                },
                text,
                last,
            },
            false,
        )?;
        drop(retained);
        pages += 1;
        max_page_us = max_page_us.max(page_start.elapsed().as_micros());
        start = end;
        if !last {
            sequence = sequence.checked_next().ok_or(ErrorCode::Fault)?;
            continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
            requested = next;
        }
    }
    assert_eq!(pages, 270);
    assert!(coverage.is_complete() && transaction.declared_end());
    assert_eq!(coverage.utf8_end(), 1_100_005);
    assert!(!transaction.terminate(DocumentTerminal::Complete));
    assert!(transaction.terminate(DocumentTerminal::Cancelled));
    drop(transaction);
    let (current, high_water) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    assert_eq!(current, 0);
    assert!(high_water <= DOCUMENT_CACHE_BYTES);

    // Independently revoke the fixture authorization after a native page
    // returns. Its acquired bytes must not advance shared page order.
    key.transfer = key.transfer.checked_next().ok_or(ErrorCode::Fault)?;
    key.source_sequence = key.source_sequence.checked_next().ok_or(ErrorCode::Fault)?;
    if !independent() || sink.publish_live_contexts(generation, &[context])? != generation {
        return Err(ErrorCode::Stale);
    }
    let mut cancelled = begin(key)?;
    let revocation = std::cell::Cell::new(false);
    let guarded = || !revocation.get() && independent();
    let header = DocumentPageHeader {
        key,
        sequence: Sequence::FIRST,
        requested: None,
        next: None,
    };
    let prepared = acquire_fixture_range(
        &cancelled,
        header,
        FixtureRange {
            reader: &reader,
            pid,
            anchor,
            original_key: key,
            extent_utf16: extent,
            range_utf16: 0..4096,
            original_authority: &guarded,
        },
    )
    .map_err(native_error)?;
    revocation.set(true);
    assert!(matches!(
        prepared.accept(&mut cancelled),
        AxPageAcceptance::Rejected(DocumentAdmissionError::Stale)
    ));
    assert!(!cancelled.declared_end());
    assert!(cancelled.terminate(DocumentTerminal::Cancelled));
    assert!(!cancelled.terminate(DocumentTerminal::Superseded));
    drop(cancelled);
    assert_eq!(sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0, 0);
    println!(
        r#"{{"event":"doc_p01_ax_shared_credit","status":"PASS","utf16_units":{extent},"utf8_bytes":{},"pages":{pages},"elapsed_ms":{},"max_page_us":{max_page_us},"cache_high_water":{high_water},"revoked_after_acquisition":true,"cache_drained":true,"complete_disabled":true,"synthetic_revision_only":true}}"#,
        coverage.utf8_end(),
        traversal.elapsed().as_millis()
    );
    Ok(())
}
