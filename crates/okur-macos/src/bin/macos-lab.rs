//! Native opt-in fixture-only AX probe. No global event recording, no key injection.
#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(okur_macos::on_main_run_loop(run));
}
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("macos-lab: native AX probe requires macOS");
    std::process::exit(77);
}

#[cfg(target_os = "macos")]
fn run() -> i32 {
    use std::time::{Duration, Instant};
    use xa11y_macos::{ReaderSession, ReaderTextError};
    let mut args = std::env::args().skip(1);
    let command = args.next();
    if matches!(
        command.as_deref(),
        Some("--fixture-document-structure" | "--fixture-document-structure-full")
    ) {
        let full = command.as_deref() == Some("--fixture-document-structure-full");
        return match (args.next().and_then(|v| v.parse::<i32>().ok()), args.next()) {
            (Some(pid), None) if pid > 0 => fixture_document_structure(pid, full),
            _ => 2,
        };
    }
    if command.as_deref() == Some("--fixture-document-ranges") {
        return match (
            args.next().and_then(|v| v.parse::<i32>().ok()),
            args.next().map(std::path::PathBuf::from),
            args.next(),
        ) {
            (Some(pid), Some(directory), None) if pid > 0 => {
                fixture_document_ranges(pid, &directory)
            }
            _ => 2,
        };
    }
    if command.as_deref() == Some("--fixture-structure-demand") {
        return match (
            args.next().and_then(|v| v.parse::<i32>().ok()),
            args.next().map(std::path::PathBuf::from),
            args.next(),
        ) {
            (Some(pid), Some(directory), None) if pid > 0 => {
                fixture_structure_demand(pid, &directory)
            }
            _ => 2,
        };
    }
    if command.as_deref() == Some("--fixture-structural-receipt") {
        return match (
            args.next().and_then(|v| v.parse::<i32>().ok()),
            args.next().map(std::path::PathBuf::from),
            args.next(),
        ) {
            (Some(pid), Some(directory), None) if pid > 0 => {
                fixture_structural_receipt(pid, &directory)
            }
            _ => 2,
        };
    }
    if command.as_deref() == Some("--fixture-recovery") {
        let pid = args.next().and_then(|value| value.parse::<i32>().ok());
        let directory = args.next().map(std::path::PathBuf::from);
        return match (pid, directory, args.next()) {
            (Some(pid), Some(directory), None) if pid > 0 => fixture_recovery(pid, &directory),
            _ => 2,
        };
    }
    if command.as_deref() == Some("--tap-smoke") {
        return if args.next().is_none() {
            okur_macos::lab_tap_smoke()
        } else {
            2
        };
    }
    if command.as_deref() == Some("--speech-controls") {
        return if args.next().is_none() {
            okur_macos::speech::lab_speech_controls()
        } else {
            2
        };
    }
    if command.as_deref() == Some("--speech-smoke") {
        return if args.next().is_none() {
            speech_smoke()
        } else {
            2
        };
    }
    if command.as_deref() == Some("--preflight") && args.next().is_none() {
        let granted = xa11y_macos::reader_accessibility_trusted();
        println!("{{\"event\":\"preflight\",\"accessibility\":{}}}", granted);
        return if granted { 0 } else { 77 };
    }
    if command.as_deref() != Some("--fixture-pid") {
        eprintln!("Usage: macos-lab --preflight | --tap-smoke | --speech-smoke | --speech-controls | --fixture-recovery PID DIR | --fixture-pid PID [--require-scenario] (synthetic fixture only)");
        return 2;
    }
    let Some(pid) = args
        .next()
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|n| *n > 0)
    else {
        return 2;
    };
    let require_scenario = match args.next().as_deref() {
        None => false,
        Some("--require-scenario") => true,
        _ => return 2,
    };
    if args.next().is_some() || !okur_macos::lab_fixture_allowed(pid) {
        eprintln!("Refusing probe: target is not the running AllAloud synthetic fixture");
        return 2;
    }
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(r#"{{"status":"permission-blocked","permission":"accessibility"}}"#);
        return 77;
    }
    let Ok(mut session) = ReaderSession::new() else {
        println!(r#"{{"status":"initialization-failed"}}"#);
        return 1;
    };
    let mut evidence = okur_macos::lab::FixtureEvidence::default();
    let mut samples = Vec::new();
    let mut last = None;
    let mut focus_changes = 0;
    let mut stale_leases_rejected = 0;
    let mut current_leases_observed = 0;
    let mut window_passed = false;
    let mut action_attempted = false;
    let mut action_receipt = false;
    let mut action_observed = false;
    let mut native_line_samples = 0usize;
    let mut collapsed_samples = 0usize;
    let mut wrap_samples = 0usize;
    let mut text_samples = Vec::new();
    let mut text_failures = 0usize;
    let mut large_rejected = false;
    let mut large_fragment: Option<Result<bool, ReaderTextError>> = None;
    let mut native_snapshot_samples = Vec::new();
    let mut foreground_matches = 0;
    let mut foreground_unavailable = 0;
    let mut system_unavailable = 0;
    let mut workspace_matches = 0;
    let mut direct_focus_available = false;
    let mut direct_window_available = false;
    let mut snapshot_failures = 0;
    let mut iterations = 0u32;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(if require_scenario { 27 } else { 15 }) {
        if !okur_macos::lab_fixture_allowed(pid) {
            break;
        }
        let began = Instant::now();
        // Never query another application's attributes, even if it becomes active.
        system_unavailable += usize::from(session.system_focused_pid().is_none());
        let focused_pid = session.focused_pid();
        foreground_unavailable += usize::from(focused_pid.is_none());
        workspace_matches += usize::from(okur_macos::lab_fixture_frontmost(pid));
        if iterations.is_multiple_of(8) {
            let (window, focus) = session.application_focus_available(pid);
            direct_window_available |= window;
            direct_focus_available |= focus;
        }
        iterations = iterations.saturating_add(1);
        if focused_pid == Some(pid) {
            foreground_matches += 1;
            let snapshot_started = Instant::now();
            if let Some(sample) = session.snapshot_for_pid(pid) {
                native_snapshot_samples.push(snapshot_started.elapsed().as_micros());
                if sample.application_pid != pid {
                    continue;
                }
                let elapsed_us = u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX);
                samples.push(elapsed_us);
                let generation = sample.focus_generation;
                evidence.observe_focus(
                    sample.element.role,
                    sample.element.states.checked,
                    sample.password,
                    sample.element.name.is_some()
                        || sample.element.value.is_some()
                        || sample.element.description.is_some(),
                );
                if last != Some(generation) {
                    focus_changes += 1;
                    if focus_changes == 1 {
                        println!(
                            "{{\"event\":\"first_focus_observed\",\"elapsed_ms\":{}}}",
                            start.elapsed().as_millis()
                        );
                    }
                    if require_scenario {
                        if let Some(previous) = last {
                            if !session.focus_is_current(previous, sample.window_generation) {
                                stale_leases_rejected += 1;
                            }
                        }
                        if session.focus_is_current(generation, sample.window_generation) {
                            current_leases_observed += 1;
                        }
                    }
                    last = Some(generation);
                    // Emit only structural metadata, never labels, titles, values or text.
                    println!("{{\"event\":\"focus\",\"generation\":{},\"role\":\"{:?}\",\"secure\":{},\"ax_us\":{}}}",
                        generation, sample.element.role, sample.password, elapsed_us);
                }
                if require_scenario
                    && !window_passed
                    && sample.element.role == xa11y_core::Role::Button
                {
                    if let Some(elements) = session.read_window(sample.window_generation) {
                        let controls = okur_macos::window::controls(&elements);
                        use okur_core::window_walk::ControlKind;
                        window_passed = controls.iter().any(|c| c.kind == ControlKind::Button)
                            && controls.iter().any(|c| c.kind == ControlKind::CheckBox)
                            && controls.iter().any(|c| c.kind == ControlKind::Edit)
                            && controls.iter().all(|c| {
                                c.value.is_none()
                                    && (c.kind != ControlKind::Edit || c.name.is_empty())
                            });
                        println!(
                            "{{\"event\":\"window_walk\",\"passed\":{window_passed},\"nodes\":{}}}",
                            elements.len()
                        );
                    }
                }
                if require_scenario
                    && evidence.passed()
                    && window_passed
                    && sample.element.role == xa11y_core::Role::CheckBox
                    && okur_macos::lab_text_allowed(pid)
                {
                    if !action_attempted
                        && sample.element.states.checked == Some(xa11y_core::Toggled::Off)
                    {
                        action_attempted = true;
                        let receipt = session.press_fixture_checkbox(pid, generation);
                        action_receipt = receipt == Some(0);
                        println!("{{\"event\":\"fixture_action_receipt\",\"dispatched\":{},\"accepted\":{action_receipt}}}", receipt.is_some());
                    } else if action_receipt
                        && sample.element.states.checked == Some(xa11y_core::Toggled::On)
                    {
                        action_observed = true;
                    }
                }
                if !sample.password && okur_macos::lab_text_allowed(pid) {
                    let text_started = Instant::now();
                    let acquired =
                        session.read_text_checked(generation, okur_macos::text::MAX_TEXT_UNITS);
                    if let Ok(raw) = acquired {
                        text_samples.push(text_started.elapsed().as_micros());
                        if require_scenario
                            && raw.length == 0
                            && raw
                                .text
                                .find("wrap-anchor")
                                .and_then(|byte| raw.text.get(..byte))
                                .is_some_and(|prefix| {
                                    prefix.encode_utf16().count().saturating_add(2) == raw.start
                                })
                        {
                            wrap_samples += 1;
                            if let Some((start, length)) = raw.line {
                                println!("{{\"event\":\"wrapped_line\",\"caret_utf16\":{},\"start_utf16\":{start},\"length_utf16\":{length}}}", raw.start);
                            }
                        }
                        if let Some(context) = okur_macos::text::context_with_line(
                            raw.text, raw.start, raw.length, raw.line,
                        ) {
                            if context.selection.is_none() {
                                collapsed_samples += 1;
                                native_line_samples += usize::from(context.line.is_some());
                            }
                            evidence.observe_caret(context.caret, context.selection);
                            evidence.observe_selected_text(&context.text, context.selection);
                            println!("{{\"event\":\"caret\",\"generation\":{},\"scalar_offset\":{},\"selection\":{}}}", generation, context.caret, context.selection.is_some());
                        }
                    } else if let Err(error) = acquired {
                        if sample.element.role == xa11y_core::Role::TextArea {
                            text_failures += 1;
                            println!("{{\"event\":\"text_status\",\"status\":\"{error:?}\"}}");
                            if require_scenario && error == ReaderTextError::Oversize {
                                large_rejected = true;
                                if !matches!(large_fragment, Some(Ok(true))) {
                                    large_fragment =
                                        Some(session.probe_fixture_large_line(pid, generation));
                                }
                            }
                        }
                    }
                }
            } else {
                snapshot_failures += 1;
            }
        }
        if require_scenario && evidence.passed() && window_passed && action_observed {
            break;
        }
        session.wait(Duration::from_millis(120));
    }
    println!("{{\"event\":\"scope_diagnostics\",\"iterations\":{iterations},\"foreground_matches\":{foreground_matches},\"foreground_unavailable\":{foreground_unavailable},\"system_unavailable\":{system_unavailable},\"workspace_matches\":{workspace_matches},\"direct_window_available\":{direct_window_available},\"direct_focus_available\":{direct_focus_available},\"snapshot_failures\":{snapshot_failures}}}");
    println!("{{\"event\":\"native_visual_line\",\"collapsed_samples\":{collapsed_samples},\"provider_line_samples\":{native_line_samples}}}");
    println!("{{\"event\":\"wrapped_line_samples\",\"samples\":{wrap_samples}}}");
    fn timing(name: &str, samples: &mut [u128], failures: usize) {
        samples.sort_unstable();
        let n = samples.len();
        let pct = |p: usize| {
            samples
                .get(n.saturating_mul(p).div_ceil(100).saturating_sub(1))
                .copied()
                .unwrap_or_default()
        };
        println!("{{\"event\":\"latency\",\"stage\":\"{name}\",\"samples\":{n},\"failures\":{failures},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{}}}", pct(50), pct(95), pct(99), samples.last().copied().unwrap_or_default());
    }
    timing(
        "native_snapshot",
        &mut native_snapshot_samples,
        snapshot_failures,
    );
    timing("native_text_acquisition", &mut text_samples, text_failures);
    samples.sort_unstable();
    let maximum = samples.last().copied().unwrap_or_default();
    let n = samples.len();
    let percentile = |p: usize| {
        samples
            .get(n.saturating_mul(p).div_ceil(100).saturating_sub(1))
            .copied()
            .unwrap_or_default()
    };
    // This measures AX snapshot work, not input-to-audible speech latency.
    println!("{{\"event\":\"summary\",\"samples\":{n},\"focus_changes\":{focus_changes},\"ax_p50_us\":{},\"ax_p95_us\":{},\"ax_p99_us\":{},\"ax_max_us\":{maximum}}}", percentile(50),percentile(95),percentile(99));
    if require_scenario {
        println!("{{\"event\":\"acceptance\",\"passed\":{},\"button\":{},\"checkbox_off\":{},\"checkbox_on\":{},\"secure\":{},\"caret_start\":{},\"caret_word\":{},\"selected_word\":{},\"privacy_violation\":{}}}", evidence.passed(), evidence.button, evidence.checkbox_off, evidence.checkbox_on, evidence.secure, evidence.caret_start, evidence.caret_word, evidence.selected_word, evidence.privacy_violation);
        println!(
            "{{\"event\":\"unicode_selection\",\"emoji\":{},\"rtl\":{}}}",
            evidence.selected_emoji, evidence.selected_rtl
        );
        println!("{{\"event\":\"fixture_action_observed\",\"passed\":{action_observed}}}");
        let leases_passed = focus_changes > 1
            && stale_leases_rejected == focus_changes - 1
            && current_leases_observed > 0;
        println!("{{\"event\":\"focus_leases\",\"passed\":{leases_passed},\"retired_rejected\":{stale_leases_rejected},\"current_observed\":{current_leases_observed}}}");
        let (fragment_status, fragment_ok) = match large_fragment {
            Some(Ok(true)) => ("PASS", true),
            Some(Err(ReaderTextError::Unsupported | ReaderTextError::Missing)) => {
                ("UNSUPPORTED", true)
            }
            _ => ("FAIL", false),
        };
        println!("{{\"event\":\"large_document\",\"full_context_rejected\":{large_rejected},\"bounded_fragment_status\":\"{fragment_status}\"}}");
        return if evidence.passed()
            && window_passed
            && action_observed
            && large_rejected
            && fragment_ok
            && leases_passed
        {
            0
        } else {
            1
        };
    }
    if n == 0 {
        1
    } else {
        0
    }
}

/// Explicit local test with synthetic utterances. Delegate starts are not acoustic timestamps.
#[cfg(target_os = "macos")]
fn speech_smoke() -> i32 {
    use okur_core::settings::Synthesizer;
    use okur_runtime::SynthesizerFactory;
    use std::time::{Duration, Instant};
    let factory = okur_macos::speech::MacSynthesizers::default();
    let Ok(mut engine) = factory.make(Synthesizer::Auto) else {
        eprintln!("Native speech initialization failed");
        return 1;
    };
    let began = Instant::now();
    let run = (|| -> Result<bool, okur_runtime::TtsError> {
        let voices = engine.get_voices();
        let selected = voices.iter().find(|voice| {
            voice
                .language
                .as_deref()
                .is_some_and(|lang| lang.starts_with("en"))
        });
        println!(
            "{{\"event\":\"voice_catalog\",\"count\":{},\"english_voice_available\":{}}}",
            voices.len(),
            selected.is_some()
        );
        if let Some(voice) = selected {
            engine.set_voice(&voice.id)?;
            println!(
                "{{\"event\":\"explicit_voice_selected\",\"id\":{:?}}}",
                voice.id
            );
        } else {
            println!("{{\"event\":\"explicit_voice_selected\",\"status\":\"BLOCKED\"}}");
        }
        if engine
            .set_voice("org.allaloud.invalid.synthetic.voice")
            .is_ok()
        {
            return Ok(false);
        }
        engine.speak_marked("AllAloud speech test, first line.", 1, 0, true)?;
        engine.speak_marked("Second line.", 2, 0, false)?;
        engine.speak_marked("Third line.", 3, 4, false)?;
        let mut marks = Vec::new();
        while began.elapsed() < Duration::from_secs(15) {
            if let Some(mark) = engine.reached() {
                println!(
                    "{{\"event\":\"speech_started\",\"mark\":{},\"elapsed_ms\":{}}}",
                    mark,
                    began.elapsed().as_millis()
                );
                marks.push(mark);
            }
            if marks.last() == Some(&3) && !engine.is_speaking() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if marks != [1, 2, 3] || engine.is_speaking() {
            return Ok(false);
        }
        engine.speak_marked(
            "This test utterance should be interrupted before all of its words have been spoken.",
            4,
            0,
            true,
        )?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if engine.reached() == Some(4) {
                engine.stop()?;
                let stop = Instant::now();
                engine.wait_until_done(2000)?;
                println!(
                    "{{\"event\":\"speech_stopped\",\"elapsed_ms\":{}}}",
                    stop.elapsed().as_millis()
                );
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(false)
    })();
    let _ = engine.stop();
    let passed = matches!(run, Ok(true));
    println!("{{\"event\":\"speech_acceptance\",\"passed\":{passed},\"audible_verified\":false}}");
    if passed {
        0
    } else {
        1
    }
}

// Explicit synthetic provider lifecycle probe. The harness creates the private
// handshake directory and launches both instances. No user application actions.
#[cfg(target_os = "macos")]
fn fixture_structure_demand(pid: i32, directory: &std::path::Path) -> i32 {
    use std::io::Read;
    use std::time::{Duration, Instant};
    use xa11y_macos::{ReaderSession, ReaderTextError};
    if !directory.is_dir() || !okur_macos::lab_fixture_allowed(pid) {
        return 2;
    }
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(r#"{{"status":"permission-blocked","permission":"accessibility"}}"#);
        return 77;
    }
    let basic = || okur_macos::lab_fixture_guard_failure(pid).is_none();
    let journal = directory.join("structure-revision");
    let original = format!("{pid}:structure-root:1");
    let revised = format!("{pid}:structure-root:2");
    let matches = |path: &std::path::Path, expected: &[u8]| {
        let Ok(mut file) = std::fs::File::open(path) else {
            return false;
        };
        let mut bytes = [0u8; 64];
        let Some(prefix) = bytes.get_mut(..expected.len()) else {
            return false;
        };
        if file.read_exact(prefix).is_err() || prefix != expected {
            return false;
        }
        let mut eof = [0u8; 1];
        file.read(&mut eof).is_ok_and(|n| n == 0)
    };
    let authority = || basic() && matches(&journal, original.as_bytes());
    let Ok(mut reader) = ReaderSession::new() else {
        return 1;
    };
    let started = Instant::now();
    let receipt = loop {
        if started.elapsed() >= Duration::from_secs(5) {
            eprintln!("Original native structural demand fixture unavailable");
            return 1;
        }
        if authority() {
            match reader.structure_observation_for_pid_guarded(pid, authority) {
                Ok(receipt) => break receipt,
                Err(ReaderTextError::Unsupported) => {
                    eprintln!("Required structural notification registration unavailable");
                    return 1;
                }
                Err(_) => {}
            }
        }
        reader.wait(Duration::from_millis(25));
    };
    let mut destination = [usize::MAX; 8];
    let mut first = [usize::MAX; 8];
    // Demand middle FIRST. Direct native ordinals, not a sequential scan,
    // a W3 directory, or an invented provider occurrence/token registry.
    for (index, offset) in [50000usize, 99993, 0, 50000, 100001]
        .into_iter()
        .enumerate()
    {
        destination.fill(usize::MAX);
        let began = Instant::now();
        let result =
            reader.fixture_structure_window_into(&receipt, 2, offset, &mut destination, authority);
        let count = (100001 - offset).min(destination.len());
        if result != Ok((100001, count)) {
            eprintln!("Native structural demand failed at ordinal={offset}: {result:?}");
            return 1;
        }
        if !destination
            .iter()
            .take(count)
            .copied()
            .eq(offset..offset + count)
            || destination
                .iter()
                .skip(count)
                .any(|value| *value != usize::MAX)
        {
            return 1;
        }
        if index == 0 {
            first = destination;
        }
        if index == 3 && first != destination {
            return 1;
        }
        println!(
            r#"{{"event":"native_structure_requested_window","offset":{offset},"count":{count},"elapsed_us":{},"same_original_receipt":true,"published":false}}"#,
            began.elapsed().as_micros()
        );
        reader.wait(Duration::from_millis(1));
    }
    let mut oversized = [usize::MAX; 65];
    if reader.fixture_structure_window_into(&receipt, 2, 0, &mut oversized, authority)
        != Err(ReaderTextError::Oversize)
        || oversized.iter().any(|value| *value != usize::MAX)
    {
        return 1;
    }
    if std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("structure-revise"))
        .is_err()
    {
        return 1;
    }
    let transition = Instant::now();
    // No native content calls or authority refresh while awaiting witness
    // loss. Stop the old receipt at the first independently observed loss.
    while matches(&journal, original.as_bytes()) {
        if transition.elapsed() >= Duration::from_secs(2) || !basic() {
            return 1;
        }
        reader.wait(Duration::from_millis(5));
    }
    destination.fill(usize::MAX);
    let retirement = Instant::now();
    if reader.fixture_structure_window_into(&receipt, 2, 50000, &mut destination, authority)
        != Err(ReaderTextError::Stale)
        || reader.observation_unrevoked(&receipt)
        || destination.iter().any(|value| *value != usize::MAX)
    {
        return 1;
    }
    let retirement_us = retirement.elapsed().as_micros();
    let pid_bytes = pid.to_string();
    while !matches(&journal, revised.as_bytes())
        || !matches(&directory.join("structure-revised"), pid_bytes.as_bytes())
    {
        if transition.elapsed() >= Duration::from_secs(2) || !basic() {
            return 1;
        }
        reader.wait(Duration::from_millis(5));
    }
    // Even if a caller's predicate becomes permissive, the original
    // receipt was retired. Never acquire the replacement as the old one.
    if reader.fixture_structure_window_into(&receipt, 2, 50000, &mut destination, basic)
        != Err(ReaderTextError::Stale)
        || destination.iter().any(|value| *value != usize::MAX)
    {
        return 1;
    }
    println!(
        r#"{{"event":"native_structure_demand","status":"PASS","extent":100001,"requested_windows":5,"verified_children":32,"max_requested_children":8,"middle_first":true,"refetch_exact":true,"same_count_reorder":true,"old_receipt_retired":true,"unchanged_rejected_destination":true,"retirement_us":{retirement_us},"shared_credit":false,"published":false}}"#
    );
    0
}

#[cfg(target_os = "macos")]
fn fixture_structural_receipt(pid: i32, directory: &std::path::Path) -> i32 {
    use std::io::Read;
    use std::time::{Duration, Instant};
    use xa11y_macos::{ReaderSession, ReaderTextError};
    if !directory.is_dir() || !okur_macos::lab_fixture_allowed(pid) {
        return 2;
    }
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(r#"{{"status":"permission-blocked","permission":"accessibility"}}"#);
        return 77;
    }
    let allowed = || okur_macos::lab_fixture_guard_failure(pid).is_none();
    let Ok(mut reader) = ReaderSession::new() else {
        return 1;
    };
    let started = Instant::now();
    // Only pre-observation readiness may poll. Once the original receipt
    // exists, a failed revalidation cannot be retried or retargeted.
    let original = loop {
        if started.elapsed() >= Duration::from_secs(5) {
            eprintln!("Initial structural fixture not available");
            return 1;
        }
        if allowed() {
            match reader.structure_observation_for_pid_guarded(pid, allowed) {
                Ok(receipt) => break receipt,
                Err(ReaderTextError::Unsupported) => {
                    println!(
                        r#"{{"event":"native_structure_receipt","status":"UNSUPPORTED","reason":"required-registration"}}"#
                    );
                    return 1;
                }
                Err(_) => {}
            }
        }
        reader.wait(Duration::from_millis(25));
    };
    let before = original.structure();
    if !reader.revalidate_observation(&original, allowed)
        || reader.fixture_scalar_role(pid, before.anchor.focus_generation, allowed)
            != Ok(xa11y_core::Role::Button)
    {
        return 1;
    }
    let Ok(fresh) = reader.structure_observation_for_pid_guarded(pid, allowed) else {
        eprintln!("Independent successor observation failed");
        return 1;
    };
    if fresh.structure() != before
        || reader.observation_unrevoked(&original)
        || reader.revalidate_observation(&original, allowed)
        || !reader.revalidate_observation(&fresh, allowed)
    {
        eprintln!("Superseded observation was reused or revoked its successor");
        return 1;
    }
    // This signal requests only the consented provider's own first-responder
    // transition; no input injection or external activation.
    if std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("trigger"))
        .is_err()
    {
        return 1;
    }
    let transition = Instant::now();
    let switched = || {
        let Ok(mut file) = std::fs::File::open(directory.join("switch")) else {
            return false;
        };
        let mut bytes = [0u8; 9];
        file.read(&mut bytes)
            .is_ok_and(|n| n == 8 && bytes.get(..8) == Some(b"checkbox"))
    };
    while !switched() {
        if transition.elapsed() >= Duration::from_secs(4) || !allowed() {
            eprintln!("Independent focus switch not observed");
            return 1;
        }
        reader.wait(Duration::from_millis(5));
    }
    let negative_notice = !reader.observation_unrevoked(&fresh);
    if reader.revalidate_observation(&fresh, allowed) || reader.observation_unrevoked(&fresh) {
        eprintln!("Original receipt survived actual native focus switch");
        return 1;
    }
    let Ok(changed) = reader.structure_observation_for_pid_guarded(pid, allowed) else {
        eprintln!("Fresh structure after witnessed transition unavailable");
        return 1;
    };
    let after = changed.structure();
    if after.application_pid != pid
        || after.anchor.process_generation != before.anchor.process_generation
        || after.anchor.window_generation != before.anchor.window_generation
        || after.anchor.focus_generation <= before.anchor.focus_generation
        || reader.fixture_scalar_role(pid, after.anchor.focus_generation, allowed)
            != Ok(xa11y_core::Role::CheckBox)
        || !reader.revalidate_observation(&changed, allowed)
        || reader.observation_unrevoked(&fresh)
    {
        return 1;
    }
    // A caller policy denial revokes the original stamp permanently. A
    // subsequent permissive predicate cannot restore it.
    if reader.revalidate_observation(&changed, || false)
        || reader.observation_unrevoked(&changed)
        || reader.revalidate_observation(&changed, allowed)
    {
        return 1;
    }
    drop(reader);
    let Ok(replacement) = ReaderSession::new() else {
        return 1;
    };
    if replacement.observation_unrevoked(&changed) || replacement.observation_unrevoked(&original) {
        return 1;
    }
    println!(
        r#"{{"event":"native_structure_receipt","status":"PASS","original_superseded":true,"successor_not_revoked":true,"independent_focus_switch":true,"negative_notice_before_revalidation":{negative_notice},"old_focus_rejected":true,"policy_retired":true,"owner_replacement_rejected":true,"positive_authority":false,"elapsed_ms":{}}}"#,
        started.elapsed().as_millis()
    );
    0
}

#[cfg(target_os = "macos")]
fn fixture_recovery(first_pid: i32, directory: &std::path::Path) -> i32 {
    use okur_core::semantic_contract::{ErrorCode, ProviderInstanceId, ScopeMatch, SessionId};
    use okur_macos::focus_scope::FocusScope;
    use std::time::{Duration, Instant};
    use xa11y_macos::ReaderSession;

    if !directory.is_dir() || !okur_macos::lab_fixture_allowed(first_pid) {
        return 2;
    }
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(r#"{{"status":"permission-blocked","permission":"accessibility"}}"#);
        return 77;
    }
    let Ok(mut session) = ReaderSession::new() else {
        return 1;
    };
    let start = Instant::now();
    let first = loop {
        if start.elapsed() >= Duration::from_secs(8) {
            return 1;
        }
        if okur_macos::lab_fixture_allowed(first_pid) {
            if let Some(sample) = session.snapshot_for_pid(first_pid) {
                if sample.element.role == xa11y_core::Role::Button
                    && session.focus_is_current(sample.focus_generation, sample.window_generation)
                    && session.read_window(sample.window_generation).is_some()
                {
                    break sample;
                }
            }
        }
        session.wait(Duration::from_millis(80));
    };
    // Validate actual native lifetime and window/focus evidence, then issue
    // opaque shared focus scopes. This fixture is not a live C1 event sink.
    let Some(original_anchor) =
        session.verified_anchor(first.focus_generation, first.window_generation)
    else {
        return 1;
    };
    let mut provider = ProviderInstanceId::FIRST;
    let mut scope_tracker = FocusScope::new(SessionId::FIRST, provider);
    let Ok(original_scope) = scope_tracker.observe(original_anchor.into()) else {
        return 1;
    };
    if scope_tracker.observe(original_anchor.into()) != Ok(original_scope) {
        return 1;
    }
    // Inject only a content-policy denial, not an actual TCC change.
    // This runs on the existing fixture owner, with no synthetic input.
    let denied = session
        .snapshot_for_pid_guarded(first_pid, || false)
        .is_none()
        && !session.focus_is_current(first.focus_generation, first.window_generation)
        && session.read_window(first.window_generation).is_none();
    println!(r#"{{"event":"guarded_capture_denial","passed":{denied}}}"#);
    if !denied
        || session
            .verified_anchor(first.focus_generation, first.window_generation)
            .is_some()
    {
        return 1;
    }
    scope_tracker.retire();
    if scope_tracker.observe(original_anchor.into()) != Err(ErrorCode::ProviderLost) {
        return 1;
    }
    // Independently reacquire the same native fixture; the original lease
    // cannot become valid again after policy denial.
    let reacquire_start = Instant::now();
    let first = loop {
        if reacquire_start.elapsed() >= Duration::from_secs(8) {
            return 1;
        }
        if let Some(sample) = session.snapshot_for_pid_guarded(first_pid, || true) {
            if sample.focus_generation > first.focus_generation
                && sample.window_generation > first.window_generation
                && session.focus_is_current(sample.focus_generation, sample.window_generation)
            {
                break sample;
            }
        }
        session.wait(Duration::from_millis(80));
    };
    let Some(fresh_anchor) =
        session.verified_anchor(first.focus_generation, first.window_generation)
    else {
        return 1;
    };
    let Some(next_provider) = provider.checked_next() else {
        return 1;
    };
    provider = next_provider;
    scope_tracker = FocusScope::new(SessionId::FIRST, provider);
    let Ok(fresh_scope) = scope_tracker.observe(fresh_anchor.into()) else {
        return 1;
    };
    if fresh_anchor.process_generation <= original_anchor.process_generation
        || original_scope
            .scope
            .matches(fresh_scope.scope, ScopeMatch::Provider)
    {
        return 1;
    }
    println!(r#"{{"event":"recovery_first_lease","passed":true}}"#);
    if std::fs::write(directory.join("exit-first"), b"observed").is_err() {
        return 1;
    }
    let lost_start = Instant::now();
    while okur_macos::lab_fixture_allowed(first_pid) {
        if lost_start.elapsed() >= Duration::from_secs(8) {
            return 1;
        }
        session.wait(Duration::from_millis(80));
    }
    // Scoped read explicitly refuses a missing or unrelated PID.
    let retired = session.snapshot_for_pid(first_pid).is_none()
        && !session.focus_is_current(first.focus_generation, first.window_generation)
        && session.read_window(first.window_generation).is_none();
    println!(
        "{{\"event\":\"recovery_old_lease_retired\",\"passed\":{retired},\"elapsed_ms\":{}}}",
        lost_start.elapsed().as_millis()
    );
    if !retired || std::fs::write(directory.join("first-lost"), b"observed").is_err() {
        return 1;
    }
    scope_tracker.retire();
    if scope_tracker.observe(fresh_anchor.into()) != Err(ErrorCode::ProviderLost) {
        return 1;
    }
    let Some(next_provider) = provider.checked_next() else {
        return 1;
    };
    let mut replacement = FocusScope::new(SessionId::FIRST, next_provider);
    let recover_start = Instant::now();
    let recovered = loop {
        if recover_start.elapsed() >= Duration::from_secs(12) {
            break false;
        }
        if let Ok(value) = std::fs::read_to_string(directory.join("second-ready")) {
            if let Ok(pid) = value.trim().parse::<i32>() {
                if pid > 0 && pid != first_pid && okur_macos::lab_fixture_allowed(pid) {
                    if let Some(sample) = session.snapshot_for_pid(pid) {
                        if sample.element.role == xa11y_core::Role::Button
                            && sample.focus_generation > first.focus_generation
                            && sample.window_generation > first.window_generation
                            && session
                                .focus_is_current(sample.focus_generation, sample.window_generation)
                            && !session
                                .focus_is_current(first.focus_generation, first.window_generation)
                            && session.read_window(first.window_generation).is_none()
                            && session.read_window(sample.window_generation).is_some()
                        {
                            if let Some(anchor) = session
                                .verified_anchor(sample.focus_generation, sample.window_generation)
                            {
                                let scoped =
                                    replacement.observe(anchor.into()).is_ok_and(|scope| {
                                        anchor.process_generation > fresh_anchor.process_generation
                                            && !fresh_scope
                                                .scope
                                                .matches(scope.scope, ScopeMatch::Provider)
                                            && !original_scope
                                                .scope
                                                .matches(scope.scope, ScopeMatch::Focus)
                                    });
                                if scoped {
                                    break true;
                                }
                            }
                        }
                    }
                }
            }
        }
        session.wait(Duration::from_millis(80));
    };
    println!(
        "{{\"event\":\"recovery_new_lease\",\"passed\":{recovered},\"elapsed_ms\":{}}}",
        recover_start.elapsed().as_millis()
    );
    println!(r#"{{"event":"shared_focus_scope","passed":{recovered}}}"#);
    println!(r#"{{"event":"provider_restart","passed":{recovered}}}"#);
    if recovered {
        0
    } else {
        1
    }
}

#[cfg(target_os = "macos")]
fn fixture_document_ranges(pid: i32, directory: &std::path::Path) -> i32 {
    use std::time::{Duration, Instant};
    use xa11y_macos::{ReaderSession, ReaderTextError};
    if !directory.is_dir() || !okur_macos::lab_fixture_allowed(pid) {
        return 2;
    }
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(r#"{{"status":"permission-blocked","permission":"accessibility"}}"#);
        return 77;
    }
    let Ok(mut session) = ReaderSession::new() else {
        return 1;
    };
    let allowed = || okur_macos::lab_text_allowed(pid) && okur_macos::lab_fixture_frontmost(pid);
    let started = Instant::now();
    let sample = loop {
        if started.elapsed() >= Duration::from_secs(8) {
            return 1;
        }
        if let Some(sample) = session.snapshot_for_pid_guarded(pid, allowed) {
            if sample.element.role == xa11y_core::Role::TextArea {
                break sample;
            }
        }
        session.wait(Duration::from_millis(80));
    };
    let generation = sample.focus_generation;
    let count_start = Instant::now();
    let extent = match session.fixture_text_extent(pid, generation, allowed) {
        Ok(n) => n,
        Err(ReaderTextError::Unsupported) => {
            println!(r#"{{"event":"doc_p01_range_probe","status":"UNSUPPORTED"}}"#);
            return 0;
        }
        Err(e) => {
            eprintln!("DOC-P01 extent: {e:?}");
            return 1;
        }
    };
    let extent_us = count_start.elapsed().as_micros();
    if extent != 1_100_000 {
        return 1;
    }
    let mut max_us = 0;
    let mut max_capacity = 0;
    // Independent expected synthetic offsets, including surrogate and
    // combining sequences. These are demand samples, not full coverage.
    for (offset, expected) in [(0, "BEGIN"), (550000, "A😀e\u{301}אב"), (1099997, "END")] {
        let began = Instant::now();
        let fragment = match session.fixture_text_fragment(
            pid,
            generation,
            extent,
            offset,
            expected.encode_utf16().count(),
            allowed,
        ) {
            Ok(s) => s,
            Err(ReaderTextError::Unsupported) => {
                println!(r#"{{"event":"doc_p01_range_probe","status":"UNSUPPORTED"}}"#);
                return 0;
            }
            Err(e) => {
                eprintln!("DOC-P01 range: {e:?}");
                return 1;
            }
        };
        max_us = max_us.max(began.elapsed().as_micros());
        max_capacity = max_capacity.max(fragment.capacity());
        if fragment != expected {
            return 1;
        }
    }
    // Exercise the maximum permitted payload, not only short markers.
    // Compare a fixed-size expected range without constructing the full document.
    let mut full_pages = 0;
    for (offset, prefix, suffix) in [
        (0, "BEGIN", ""),
        (549990, "", ""),
        (extent - 4096, "", "END"),
    ] {
        let began = Instant::now();
        let Ok(fragment) =
            session.fixture_text_fragment(pid, generation, extent, offset, 4096, allowed)
        else {
            return 1;
        };
        max_us = max_us.max(began.elapsed().as_micros());
        max_capacity = max_capacity.max(fragment.capacity());
        let correct = if offset == 549990 {
            let mut expected = "x".repeat(10);
            expected.push_str("A😀e\u{301}אב");
            expected.push_str(&"x".repeat(4096 - 17));
            fragment == expected
        } else {
            fragment.starts_with(prefix)
                && fragment.ends_with(suffix)
                && fragment
                    .get(prefix.len()..4096 - suffix.len())
                    .is_some_and(|middle| middle.bytes().all(|b| b == b'x'))
                && fragment.len() == 4096
        };
        if !correct || fragment.encode_utf16().count() != 4096 {
            return 1;
        }
        full_pages += 1;
    }
    let malformed = session
        .fixture_text_fragment(pid, generation, extent, 550001, 1, allowed)
        .is_err();
    let oversized = session.fixture_text_fragment(pid, generation, extent, 0, 4097, allowed)
        == Err(ReaderTextError::Oversize);
    let cancelled = session.fixture_text_fragment(pid, generation, extent, 0, 5, || false)
        == Err(ReaderTextError::Protected);
    // The third policy gate in fixture_text_fragment is after the native
    // range result returns, before copying and decoding to Rust.
    let checks = std::cell::Cell::new(0usize);
    let cancelled_after = session.fixture_text_fragment(pid, generation, extent, 0, 4096, || {
        let next = checks.get() + 1;
        checks.set(next);
        next < 3 && allowed()
    }) == Err(ReaderTextError::Protected)
        && checks.get() == 3;
    println!(
        r#"{{"event":"doc_p01_full_page_probe","passed":true,"pages":{full_pages},"units_per_page":4096,"cancelled_after_native_return":{cancelled_after}}}"#
    );
    let child_started = Instant::now();
    let child_result = session.fixture_child_page(pid, generation, 0, 1, allowed);
    let child_us = child_started.elapsed().as_micros();
    let children = match child_result {
        Ok((total, 1)) if total > 0 => {
            session.fixture_child_page(pid, generation, total, 1, allowed) == Ok((total, 0))
                && session.fixture_child_page(pid, generation, 0, 65, allowed)
                    == Err(ReaderTextError::Oversize)
        }
        _ => false,
    };
    println!("{{\"event\":\"doc_p01_child_probe\",\"passed\":{children},\"first_page_us\":{child_us},\"max_requested_handles\":1}}");
    // Full sequential coverage of this immutable synthetic field only.
    // Each page is verified against an independent offset oracle and
    // released before the next acquisition. No accumulated text or index.
    let traversal_start = Instant::now();
    let mut covered = 0usize;
    let mut covered_bytes = 0usize;
    let mut pages = 0usize;
    let mut peak_capacity = 0usize;
    let mut slowest_us = 0u128;
    let mut resliced = false;
    while covered < extent {
        if traversal_start.elapsed() >= Duration::from_secs(10) {
            eprintln!("DOC-P01 full field coverage exceeded acquisition deadline");
            return 1;
        }
        let mut length = (extent - covered).min(4096);
        // Deliberately encounter a page boundary inside the known fixture
        // surrogate pair. Reject it, then request a valid smaller range,
        // never skip a unit. This is not a generic native revision token.
        if !resliced && covered < 550002 && covered + length >= 550002 {
            let split_length = 550002 - covered;
            if session
                .fixture_text_fragment(pid, generation, extent, covered, split_length, allowed)
                .is_ok()
            {
                return 1;
            }
            length = split_length - 1;
            resliced = true;
        }
        if length == 0 {
            return 1;
        }
        let began = Instant::now();
        let fragment = match session
            .fixture_text_fragment(pid, generation, extent, covered, length, allowed)
        {
            Ok(fragment) => fragment,
            Err(error) => {
                eprintln!("DOC-P01 full field fragment: {error:?}");
                return 1;
            }
        };
        if !okur_macos::lab::document_fixture_matches(covered, length, &fragment) {
            return 1;
        }
        slowest_us = slowest_us.max(began.elapsed().as_micros());
        peak_capacity = peak_capacity.max(fragment.capacity());
        covered_bytes += fragment.len();
        covered += length;
        pages += 1;
    }
    let complete_field = covered == extent && covered_bytes == extent + 5 && resliced;
    println!(
        r#"{{"event":"doc_p01_full_field_coverage","passed":{complete_field},"utf16_units":{covered},"utf8_bytes":{covered_bytes},"pages":{pages},"max_fragment_capacity":{peak_capacity},"max_fragment_us":{slowest_us},"elapsed_ms":{},"surrogate_resliced":{resliced},"revision_pinned":false}}"#,
        traversal_start.elapsed().as_millis()
    );
    if !complete_field {
        return 1;
    }
    // Exercise the native direct-to-buffer seam with fixed caller scratch
    // and destination. No DocumentCredit is claimed by this native-only test.
    let mut scratch = [0u16; 4096];
    let mut output = [0u8; 12288];
    let direct_start = Instant::now();
    let direct = session.fixture_text_fragment_into(
        pid,
        generation,
        extent,
        549990..554086,
        (&mut scratch, &mut output),
        allowed,
    );
    let direct_us = direct_start.elapsed().as_micros();
    let direct_ok = direct
        .ok()
        .and_then(|n| output.get(..n))
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .is_some_and(|text| okur_macos::lab::document_fixture_matches(549990, 4096, text));
    let checks = std::cell::Cell::new(0usize);
    output.fill(0x2a);
    let denied = session.fixture_text_fragment_into(
        pid,
        generation,
        extent,
        0..4096,
        (&mut scratch, &mut output),
        || {
            let next = checks.get() + 1;
            checks.set(next);
            next < 3 && allowed()
        },
    ) == Err(ReaderTextError::Protected)
        && checks.get() == 3
        && output.iter().all(|b| *b == 0x2a);
    println!(
        r#"{{"event":"doc_p01_direct_native_bytes","passed":{},"utf16_scratch_bytes":8192,"utf8_destination_bytes":12288,"elapsed_us":{direct_us},"post_return_denial":{denied},"shared_credit":false}}"#,
        direct_ok && denied
    );
    if !direct_ok || !denied {
        return 1;
    }
    // Independent provider-side mutation exposes why focus + extent
    // equality is insufficient for revision-pinned refetch.
    if std::fs::write(directory.join("mutate"), b"ready").is_err() {
        return 1;
    }
    let mutation_started = Instant::now();
    while mutation_started.elapsed() < Duration::from_secs(3) {
        if std::fs::read_to_string(directory.join("mutated")).is_ok_and(|s| s == "same-length") {
            break;
        }
        session.wait(Duration::from_millis(40));
    }
    let journal =
        std::fs::read_to_string(directory.join("mutated")).is_ok_and(|s| s == "same-length");
    let unchanged_extent = session.fixture_text_extent(pid, generation, allowed) == Ok(extent);
    let same_focus = session.focus_is_current(generation, sample.window_generation);
    let changed_content = session
        .fixture_text_fragment(pid, generation, extent, 0, 5, allowed)
        .is_ok_and(|s| s == "AFTER");
    let revision_limit = journal && unchanged_extent && same_focus && changed_content;
    println!(
        r#"{{"event":"doc_p01_same_length_revision_limit","passed":{revision_limit},"journal":{journal},"same_extent":{unchanged_extent},"same_focus":{same_focus},"changed_content":{changed_content},"revision_authority":false}}"#
    );
    let passed = malformed
        && oversized
        && cancelled
        && cancelled_after
        && children
        && revision_limit
        && full_pages == 3;
    println!("{{\"event\":\"doc_p01_range_probe\",\"status\":\"{}\",\"extent_utf16\":{extent},\"extent_us\":{extent_us},\"max_fragment_us\":{max_us},\"max_string_capacity\":{max_capacity},\"split_rejected\":{malformed},\"oversize_rejected\":{oversized},\"cancelled_before_acquisition\":{cancelled},\"full_coverage\":false,\"revision_pinned\":false}}",
        if passed { "PASS" } else { "FAIL" });
    if passed {
        0
    } else {
        1
    }
}

#[cfg(target_os = "macos")]
fn fixture_document_structure(pid: i32, full: bool) -> i32 {
    use std::time::{Duration, Instant};
    use xa11y_macos::{ReaderSession, ReaderTextError};
    if !okur_macos::lab_fixture_allowed(pid) {
        return 2;
    }
    if !xa11y_macos::reader_accessibility_trusted() {
        println!(r#"{{"status":"permission-blocked","permission":"accessibility"}}"#);
        return 77;
    }
    let Ok(mut session) = ReaderSession::new() else {
        return 1;
    };
    let denial = std::cell::Cell::new(None);
    let allowed = || {
        if denial.get().is_some() {
            return false;
        }
        if let Some(reason) = okur_macos::lab_fixture_guard_failure(pid) {
            denial.set(Some(reason));
            return false;
        }
        true
    };
    let started = Instant::now();
    let sample = loop {
        if started.elapsed() >= Duration::from_secs(8) {
            return 1;
        }
        if let Some(sample) = session
            .snapshot_for_pid_guarded(pid, || okur_macos::lab_fixture_guard_failure(pid).is_none())
        {
            if sample.element.role == xa11y_core::Role::Button {
                break sample;
            }
        }
        session.wait(Duration::from_millis(80));
    };
    let probe_start = Instant::now();
    let result = session.fixture_structure_probe(
        pid, sample.focus_generation, full,
        || {
            if probe_start.elapsed() >= Duration::from_secs(if full { 600 } else { 12 }) {
                denial.set(Some("deadline"));
                return false;
            }
            allowed()
        },
        |extent, samples, pages, elapsed_us, max_page_us| {
            println!(r#"{{"event":"doc_p01_wide_structure","extent":{extent},"samples":{samples},"pages":{pages},"elapsed_us":{elapsed_us},"max_page_us":{max_page_us},"identity_order_verified":true,"parent_verified":true,"full_coverage":{full}}}"#);
        }
    );
    match result {
        Ok(160) => {
            println!(
                r#"{{"event":"doc_p01_structure_probe","status":"PASS","depth_edges":160,"wide_full_coverage":{full},"revision_pinned":false,"max_child_batch":64,"cancelled_child_after_native_return":true}}"#
            );
            0
        }
        Err(ReaderTextError::Unsupported) => {
            println!(
                r#"{{"event":"doc_p01_structure_probe","status":"UNSUPPORTED","revision_pinned":false}}"#
            );
            0
        }
        other => {
            eprintln!("DOC-P01 structure capability: {other:?}");
            println!(
                r#"{{"event":"doc_p01_structure_failure","guard":"{}","elapsed_ms":{}}}"#,
                denial.get().unwrap_or("native-result"),
                probe_start.elapsed().as_millis()
            );
            println!(r#"{{"event":"doc_p01_structure_probe","status":"FAIL"}}"#);
            1
        }
    }
}
