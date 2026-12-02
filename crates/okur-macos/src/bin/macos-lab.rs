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
    if args.next().as_deref() != Some("--fixture-pid") {
        eprintln!("Usage: macos-lab --fixture-pid PID (local synthetic fixture only)");
        return 2;
    }
    let Some(pid) = args
        .next()
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|n| *n > 0)
    else {
        return 2;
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
    if n == 0 {
        1
    } else {
        0
    }
}
