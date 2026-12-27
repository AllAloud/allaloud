//! Explicit synthetic fixture tool, never starts or enables a reader.
#[cfg(target_os = "macos")]
fn run() -> i32 {
    use okur_macos::native::{preflight, read_fixture_text, FixtureError};
    let mut args = std::env::args().skip(1);
    let command = args.next();
    match command.as_deref() {
        Some("--preflight") if args.next().is_none() => {
            let state = preflight();
            println!(
                "{{\"event\":\"preflight\",\"accessibility\":{},\"input_monitoring\":{},\"secure_input\":{}}}",
                state.accessibility, state.input_monitoring, state.secure_input
            );
            if state.accessibility && !state.secure_input {
                0
            } else {
                77
            }
        }
        Some("--speech-smoke") if args.next().is_none() => {
            let (speech, status) = okur_macos::speech_probe::synthetic_speech();
            let passed = status == 0 && speech.passed();
            println!(
                "{{\"event\":\"speech_smoke\",\"passed\":{passed},\"observations\":{},\"first_onset_ms\":{},\"recovery_onset_ms\":{},\"audible_verified\":false}}",
                speech.observations, speech.first_onset_ms, speech.recovery_onset_ms
            );
            if passed {
                0
            } else {
                1
            }
        }
        Some("--fixture-speak") => {
            let Some(pid) = args
                .next()
                .and_then(|arg| arg.parse::<i32>().ok())
                .filter(|pid| *pid > 0)
            else {
                return 2;
            };
            if args.next().is_some() {
                return 2;
            }
            let sample = match okur_macos::native::read_fixture_sample(pid) {
                Ok(sample) => sample,
                Err(error) => {
                    println!("{{\"event\":\"fixture_speak\",\"admission\":\"{error:?}\"}}");
                    return if error == FixtureError::PermissionDenied {
                        77
                    } else {
                        1
                    };
                }
            };
            let plan = match okur_macos::fixture_plan::plan_for_fixture(
                sample.text,
                sample.title_verified,
            ) {
                Ok(plan) => plan,
                Err(error) => {
                    println!("{{\"event\":\"fixture_speak\",\"engine_plan\":\"{error:?}\"}}");
                    return 1;
                }
            };
            let (receipt, status) = okur_macos::speech_probe::speak_fixture_plan(&plan);
            let passed = status == 0 && receipt.passed();
            println!(
                "{{\"event\":\"fixture_speak\",\"passed\":{passed},\"engine_plan\":true,\"started\":{},\"finished\":{},\"native_idle\":{},\"max_callback_onset_ms\":{},\"audible_verified\":false}}",
                receipt.started, receipt.finished, receipt.native_idle, receipt.max_callback_onset_ms
            );
            if passed {
                0
            } else {
                1
            }
        }
        Some("--fixture-text" | "--fixture-protected" | "--fixture-background") => {
            let Some(pid) = args
                .next()
                .and_then(|arg| arg.parse::<i32>().ok())
                .filter(|pid| *pid > 0)
            else {
                return 2;
            };
            let text_probe = command.as_deref() == Some("--fixture-text");
            let caret = match args.next() {
                None => 6,
                Some(raw) if text_probe => match raw.parse::<usize>() {
                    Ok(offset) => offset,
                    Err(_) => return 2,
                },
                Some(_) => return 2,
            };
            if args.next().is_some() {
                return 2;
            }
            match read_fixture_text(pid) {
                Ok(sample) => {
                    // No raw UI contents leave the process even for the synthetic target.
                    let matched = text_probe && sample.text == "Alpha beta.\nA😀e\u{0301} אב";
                    let matched_caret = sample.caret == caret && sample.selection.is_none();
                    println!("{{\"event\":\"fixture_text\",\"expected_text\":{matched},\"expected_caret\":{matched_caret}}}");
                    if matched && matched_caret {
                        0
                    } else {
                        1
                    }
                }
                Err(error) => {
                    let expected = match command.as_deref() {
                        Some("--fixture-protected") => error == FixtureError::Protected,
                        Some("--fixture-background") => error == FixtureError::WrongTarget,
                        _ => false,
                    };
                    println!("{{\"event\":\"fixture_text\",\"status\":\"{error:?}\",\"expected_rejection\":{expected}}}");
                    if expected {
                        0
                    } else if error == FixtureError::PermissionDenied {
                        77
                    } else {
                        1
                    }
                }
            }
        }
        _ => {
            eprintln!("Usage: macos-lab --preflight | --speech-smoke | --fixture-speak PID | --fixture-text PID [expected-caret] | --fixture-protected PID | --fixture-background PID");
            2
        }
    }
}
#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(run());
}
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("macos-lab: requires an actual macOS host");
    std::process::exit(77);
}
