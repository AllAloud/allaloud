//! Native opt-in fixture-only AX probe. No global event recording, no key injection.
#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(run());
}
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("macos-lab: native AX probe requires macOS");
    std::process::exit(77);
}

#[cfg(target_os = "macos")]
fn run() -> i32 {
    use std::time::{Duration, Instant};
    use xa11y_macos::ReaderSession;
    let mut args = std::env::args().skip(1);
    let command = args.next();
    if command.as_deref() == Some("--preflight") && args.next().is_none() {
        let granted = xa11y_macos::reader_accessibility_trusted();
        println!("{{\"event\":\"preflight\",\"accessibility\":{}}}", granted);
        return if granted { 0 } else { 77 };
    }
    if command.as_deref() != Some("--fixture-pid") {
        eprintln!("Usage: macos-lab --preflight | --fixture-pid PID [--require-scenario] (synthetic fixture only)");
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
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if !okur_macos::lab_fixture_allowed(pid) {
            break;
        }
        let began = Instant::now();
        // Never query another application's attributes, even if it becomes active.
        if session.focused_pid() == Some(pid) {
            if let Some(sample) = session.snapshot_for_pid(pid) {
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
                    last = Some(generation);
                    // Emit only structural metadata, never labels, titles, values or text.
                    println!("{{\"event\":\"focus\",\"generation\":{},\"role\":\"{:?}\",\"secure\":{},\"ax_us\":{}}}",
                        generation, sample.element.role, sample.password, elapsed_us);
                }
                if !sample.password && okur_macos::lab_text_allowed(pid) {
                    if let Some(raw) =
                        session.read_text(generation, okur_macos::text::MAX_TEXT_UNITS)
                    {
                        if let Some(context) =
                            okur_macos::text::context(raw.text, raw.start, raw.length)
                        {
                            evidence.observe_caret(context.caret, context.selection);
                            println!("{{\"event\":\"caret\",\"generation\":{},\"scalar_offset\":{},\"selection\":{}}}", generation, context.caret, context.selection.is_some());
                        }
                    }
                }
            }
        }
        session.wait(Duration::from_millis(120));
    }
    samples.sort_unstable();
    let n = samples.len();
    let percentile = |p: usize| {
        samples
            .get(n.saturating_mul(p).div_ceil(100).saturating_sub(1))
            .copied()
            .unwrap_or_default()
    };
    // This measures AX snapshot work, not input-to-audible speech latency.
    println!("{{\"event\":\"summary\",\"samples\":{n},\"focus_changes\":{focus_changes},\"ax_p50_us\":{},\"ax_p95_us\":{},\"ax_p99_us\":{}}}", percentile(50),percentile(95),percentile(99));
    if require_scenario {
        println!("{{\"event\":\"acceptance\",\"passed\":{},\"button\":{},\"checkbox_off\":{},\"checkbox_on\":{},\"secure\":{},\"caret_start\":{},\"caret_word\":{},\"selected_word\":{},\"privacy_violation\":{}}}", evidence.passed(), evidence.button, evidence.checkbox_off, evidence.checkbox_on, evidence.secure, evidence.caret_start, evidence.caret_word, evidence.selected_word, evidence.privacy_violation);
        return if evidence.passed() { 0 } else { 1 };
    }
    if n == 0 {
        1
    } else {
        0
    }
}
