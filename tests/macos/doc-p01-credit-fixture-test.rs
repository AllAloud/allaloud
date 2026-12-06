//! Lab-only harness for the isolated W3 review ref. Obtains the real
//! bounded EventSink through the existing host's EventSource port.
//! Never enables native input, actions, output or live document install.
use okur_core::semantic_contract::*;
use okur_runtime::events::{LiveContext, ProviderHealth};
use okur_runtime::host::{ExitReason, ExitSender};
use okur_runtime::{EventSink, EventSource, RuntimeError};
use std::io::Read;
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    Arc,
};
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

fn doc_p01_ax_native_credit_fixture(
    sink: &EventSink,
    active: &AtomicBool,
    exit: &ExitSender,
) -> Result<(), ErrorCode> {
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
        exit.send(ExitReason::Interrupted);
        return Ok(());
    }
    let original_ticket = sink.live_generation().ok_or(ErrorCode::Stale)?;
    let witness = format!("{pid}:immutable-credit-root:1");
    let journal = directory.join("revision");
    let started = Instant::now();
    let denial = std::cell::Cell::new(None::<&'static str>);
    let acquired_pages = std::cell::Cell::new(0usize);
    let ready = std::cell::Cell::new(false);
    let basic = || {
        let reason = if !active.load(Ordering::Acquire) || sink.is_closed() {
            Some("host-retired")
        } else if started.elapsed() >= Duration::from_secs(18) {
            Some("deadline")
        } else if !xa11y_macos::reader_accessibility_trusted() {
            Some("accessibility")
        } else if secure_input() {
            Some("secure-input")
        } else if !xa11y_macos::reader_application_matches(pid, &["org.allaloud.validation"]) {
            Some("provider")
        } else if xa11y_macos::reader_frontmost_pid() != Some(pid) {
            Some("foreground")
        } else if !fixture_journal_matches(&journal, witness.as_bytes()) {
            Some("revision")
        } else if secure_input() {
            Some("secure-input")
        } else {
            None
        };
        if ready.get() {
            if let Some(reason) = reason {
                if denial.get().is_none() {
                    denial.set(Some(reason));
                    eprintln!(
                        "DOC-P01 original guard denied: {reason}; pages={}; elapsed_ms={}",
                        acquired_pages.get(),
                        started.elapsed().as_millis()
                    );
                }
            }
            denial.get().is_none()
        } else {
            reason.is_none()
        }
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
    ready.set(true);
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
    let generation = sink.publish_live_contexts(original_ticket, &[context])?;
    let original_epoch = sink.document_epoch().current();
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
            original_epoch,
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
                native_policy: &basic,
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
        acquired_pages.set(pages);
        max_page_us = max_page_us.max(page_start.elapsed().as_micros());
        start = end;
        if !last {
            sequence = sequence.checked_next().ok_or(ErrorCode::Fault)?;
            continuation = continuation.checked_next().ok_or(ErrorCode::Fault)?;
            requested = next;
        }
    }
    if pages != 270
        || !coverage.is_complete()
        || !transaction.declared_end()
        || coverage.utf8_end() != 1_100_005
        || transaction.terminate(DocumentTerminal::Complete)
        || !transaction.terminate(DocumentTerminal::Cancelled)
    {
        return Err(ErrorCode::Fault);
    }
    drop(transaction);
    let (current, high_water) = sink.document_cache_usage().ok_or(ErrorCode::Fault)?;
    if current != 0 || high_water > DOCUMENT_CACHE_BYTES {
        return Err(ErrorCode::Fault);
    }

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
            native_policy: &guarded,
        },
    )
    .map_err(native_error)?;
    revocation.set(true);
    if !matches!(
        prepared.accept(&mut cancelled),
        AxPageAcceptance::Rejected(DocumentAdmissionError::Stale)
    ) || cancelled.declared_end()
        || !cancelled.terminate(DocumentTerminal::Cancelled)
        || cancelled.terminate(DocumentTerminal::Superseded)
    {
        return Err(ErrorCode::Fault);
    }
    drop(cancelled);
    if sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 != 0 {
        return Err(ErrorCode::Fault);
    }
    // A shared terminal may retire while the native result is still owned.
    // Its real ingress/cache charge must remain until the late page drops.
    key.transfer = key.transfer.checked_next().ok_or(ErrorCode::Fault)?;
    key.source_sequence = key.source_sequence.checked_next().ok_or(ErrorCode::Fault)?;
    if !independent() || sink.publish_live_contexts(generation, &[context])? != generation {
        return Err(ErrorCode::Stale);
    }
    let mut retired = begin(key)?;
    let header = DocumentPageHeader {
        key,
        sequence: Sequence::FIRST,
        requested: None,
        next: None,
    };
    let prepared = acquire_fixture_range(
        &retired,
        header,
        FixtureRange {
            reader: &reader,
            pid,
            anchor,
            original_key: key,
            extent_utf16: extent,
            range_utf16: 0..4096,
            original_authority: &independent,
            native_policy: &basic,
        },
    )
    .map_err(native_error)?;
    let cache_held = sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0;
    let ingress_held = sink.ingress_bytes().ok_or(ErrorCode::Fault)?.0;
    if cache_held < 24576
        || ingress_held < 16384
        || !retired.terminate(DocumentTerminal::Cancelled)
        || sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 != cache_held
        || sink.ingress_bytes().ok_or(ErrorCode::Fault)?.0 != ingress_held
        || !matches!(
            prepared.accept(&mut retired),
            AxPageAcceptance::Rejected(DocumentAdmissionError::Stale)
        )
        || retired.declared_end()
    {
        return Err(ErrorCode::Fault);
    }
    drop(retired);
    if sink.document_cache_usage().ok_or(ErrorCode::Fault)?.0 != 0
        || sink.ingress_bytes().ok_or(ErrorCode::Fault)?.0 != 0
    {
        return Err(ErrorCode::Fault);
    }
    println!(
        r#"{{"event":"doc_p01_ax_terminal_retained_credit","passed":true,"cache_held":{cache_held},"ingress_held":{ingress_held},"drained":true}}"#
    );
    println!(
        r#"{{"event":"doc_p01_ax_shared_credit","status":"PASS","utf16_units":{extent},"utf8_bytes":{},"pages":{pages},"elapsed_ms":{},"max_page_us":{max_page_us},"cache_high_water":{high_water},"revoked_after_acquisition":true,"cache_drained":true,"complete_disabled":true,"synthetic_revision_only":true}}"#,
        coverage.utf8_end(),
        traversal.elapsed().as_millis()
    );
    exit.send(ExitReason::Interrupted);
    let shutdown = Instant::now();
    while active.load(Ordering::Acquire) && !sink.is_closed() {
        if shutdown.elapsed() >= Duration::from_secs(2) {
            return Err(ErrorCode::Deadline);
        }
        reader.wait(Duration::from_millis(10));
    }
    Ok(())
}

/// Existing host source port, no alternate event queue or scheduler.
pub struct FixtureSource {
    exit: ExitSender,
    active: Arc<AtomicBool>,
    status: Arc<AtomicU8>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl FixtureSource {
    pub fn new(exit: ExitSender, status: Arc<AtomicU8>) -> Self {
        Self {
            exit,
            status,
            active: Arc::new(AtomicBool::new(false)),
            worker: None,
        }
    }
}

impl EventSource for FixtureSource {
    fn start(&mut self, sink: EventSink) -> Result<(), RuntimeError> {
        self.stop()?;
        self.active.store(true, Ordering::Release);
        let active = self.active.clone();
        let status = self.status.clone();
        let exit = self.exit.clone();
        self.worker = Some(std::thread::spawn(move || {
            let result = doc_p01_ax_native_credit_fixture(&sink, &active, &exit);
            match result {
                Ok(()) => status.store(1, Ordering::Release),
                Err(code) => {
                    eprintln!("DOC-P01 shared-credit fixture failed: {code:?}");
                    status.store(2, Ordering::Release);
                    exit.send(ExitReason::RuntimeFault);
                }
            }
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), RuntimeError> {
        self.active.store(false, Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(2);
        while self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
        {
            if Instant::now() >= deadline {
                return Err(RuntimeError::EventSource(
                    "Fixture owner did not retire".into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| RuntimeError::EventSource("Fixture owner failed".into()))?;
        }
        Ok(())
    }

    fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}
