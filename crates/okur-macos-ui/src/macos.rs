//! Rust owns framing, protocol admission and the preview's settings. The
//! exception-contained AppKit bridge only renders state and reports events.
use okur_macos_ui::preview::{IsolatedProfile, Preview};
use okur_macos_ui::wire::{read_frame, WireError, WireState, MAX_FRAME_BYTES};
use okur_ui_model::{decode, encode, FromUi, ToUi};
use std::cell::RefCell;
use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

extern "C" {
    fn aa_ui_run(preview: bool) -> i32;
    fn aa_ui_post(bytes: *const u8, len: usize) -> bool;
    fn aa_ui_apply(bytes: *const u8, len: usize) -> bool;
    fn aa_ui_stop();
    fn aa_ui_eof();
}

enum Mode {
    Host,
    Preview(Box<Preview>),
}

struct State {
    wire: WireState,
    mode: Mode,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn native_apply(message: &ToUi) -> bool {
    let Ok(json) = encode(message) else {
        return false;
    };
    if json.len() > MAX_FRAME_BYTES {
        return false;
    }
    // SAFETY: the bridge synchronously consumes this valid bounded UTF-8
    // slice on the process main thread; no Rust pointer escapes the call.
    unsafe { aa_ui_apply(json.as_ptr(), json.len()) }
}

fn emit(event: &FromUi) -> bool {
    let Ok(line) = encode(event) else {
        return false;
    };
    let mut output = io::stdout().lock();
    writeln!(output, "{line}")
        .and_then(|()| output.flush())
        .is_ok()
}

impl State {
    fn apply(&mut self, message: ToUi) -> bool {
        match self.wire.incoming(message) {
            Ok(admitted) => {
                if native_apply(&admitted) {
                    return true;
                }
                // Failed native construction must not strand a host waiting
                // on a dialog that was never shown.
                if let ToUi::DialogShow { dialog } = admitted {
                    let closed = FromUi::DialogClosed { id: dialog.id };
                    let _ = self.wire.outgoing(&closed);
                    return self.deliver(&closed);
                }
                eprintln!("AllAloud native UI: a supported renderer update failed.");
                false
            }
            Err(WireError::UnsupportedDialog(id) | WireError::Busy(id)) => {
                eprintln!("AllAloud native UI: unsupported or busy dialog was refused (flat preferences only).");
                // This is a refusal of an incoming dialog, not a stale
                // native event. Report its identity explicitly to the host.
                self.deliver(&FromUi::DialogClosed { id })
            }
            Err(_) => {
                eprintln!("AllAloud native UI: unsupported or stale renderer update refused.");
                true
            }
        }
    }

    fn deliver(&mut self, event: &FromUi) -> bool {
        match &mut self.mode {
            Mode::Host => emit(event),
            Mode::Preview(preview) => {
                if matches!(event, FromUi::MainMenuCommand { id } if id == "exit") {
                    // Independent preview window only, never a reader stop.
                    // SAFETY: callback is on the native main thread.
                    unsafe { aa_ui_stop() };
                    return true;
                }
                let responses = preview.event(event);
                for response in responses {
                    if !self.apply(response) {
                        return false;
                    }
                }
                true
            }
        }
    }

    fn native_event(&mut self, event: &FromUi) -> bool {
        if !self.wire.outgoing(event) {
            // Ignore callbacks from retired/disabled controls.
            return true;
        }
        self.deliver(event)
    }
}

fn with_state(work: impl FnOnce(&mut State) -> bool) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        STATE.with(|state| {
            state
                .try_borrow_mut()
                .ok()
                .is_some_and(|mut borrowed| borrowed.as_mut().is_some_and(work))
        })
    }))
    .unwrap_or(false)
}

// SAFETY: both callbacks receive bounded copied NSData buffers valid for
// this synchronous main-thread call. No pointer is retained.
unsafe fn wire_text<'a>(bytes: *const u8, len: usize) -> Option<&'a str> {
    if bytes.is_null() || len == 0 || len > MAX_FRAME_BYTES {
        return None;
    }
    // SAFETY: caller contract above; length validated before slice creation.
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(bytes, len) }).ok()
}

#[no_mangle]
extern "C" fn aa_ui_ready() -> bool {
    with_state(|state| {
        let Mode::Preview(preview) = &mut state.mode else {
            return true;
        };
        let Some(show) = preview.open() else {
            return false;
        };
        state.apply(show)
    })
}

#[no_mangle]
unsafe extern "C" fn aa_ui_receive(bytes: *const u8, len: usize) -> bool {
    // SAFETY: copied native frame, valid until return.
    let Some(line) = (unsafe { wire_text(bytes, len) }) else {
        return false;
    };
    let Ok(message) = decode::<ToUi>(line) else {
        eprintln!("AllAloud native UI: invalid input frame.");
        return false;
    };
    with_state(|state| state.apply(message))
}

#[no_mangle]
unsafe extern "C" fn aa_ui_event(bytes: *const u8, len: usize) -> bool {
    // SAFETY: copied native event, valid until return.
    let Some(line) = (unsafe { wire_text(bytes, len) }) else {
        return false;
    };
    let Ok(event) = decode::<FromUi>(line) else {
        return false;
    };
    with_state(|state| state.native_event(&event))
}

fn input_worker() {
    let mut input = io::stdin().lock();
    loop {
        match read_frame(&mut input) {
            Ok(Some(line)) => {
                // SAFETY: aa_ui_post copies this frame, then delivers on the
                // AppKit main queue synchronously; the pointer is not retained.
                if !unsafe { aa_ui_post(line.as_ptr(), line.len()) } {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => {
                eprintln!("AllAloud native UI: input stream refused.");
                break;
            }
        }
    }
    // SAFETY: this only asks the independent helper's main queue to stop.
    unsafe { aa_ui_eof() };
}

pub fn run() -> i32 {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let mode = match first.as_deref().and_then(|value| value.to_str()) {
        None if first.is_none() => Mode::Host,
        None => return 2,
        Some("--settings-preview") => {
            let profile = match args.next() {
                None => None,
                Some(flag) if flag == "--isolated-profile-new" => {
                    let Some(path) = args.next() else { return 2 };
                    if args.next().is_some() {
                        return 2;
                    }
                    match IsolatedProfile::create(Path::new(&path)) {
                        Ok(profile) => Some(profile),
                        Err(_) => {
                            eprintln!("AllAloud preview requires a new, canonical private directory. Existing files were not opened.");
                            return 2;
                        }
                    }
                }
                Some(flag) if flag == "--isolated-profile-reopen" => {
                    let Some(path) = args.next() else { return 2 };
                    if args.next().is_some() {
                        return 2;
                    }
                    match IsolatedProfile::reopen(Path::new(&path)) {
                        Ok(profile) => Some(profile),
                        Err(_) => {
                            eprintln!("AllAloud preview can only reopen an existing marked isolated preview directory. Unmarked profiles are refused.");
                            return 2;
                        }
                    }
                }
                Some(_) => return 2,
            };
            Mode::Preview(Box::new(Preview::new(profile)))
        }
        Some("--help") => {
            println!("okur-macos-ui [--settings-preview [--isolated-profile-new ABSOLUTE_NEW_DIRECTORY | --isolated-profile-reopen ABSOLUTE_ISOLATED_DIRECTORY]]");
            return 0;
        }
        Some(_) => return 2,
    };
    let preview = matches!(mode, Mode::Preview(_));
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            wire: WireState::default(),
            mode,
        })
    });
    if !preview
        && std::thread::Builder::new()
            .name("allaloud-ui-input".into())
            .spawn(input_worker)
            .is_err()
    {
        eprintln!("AllAloud native UI: unable to start its input worker.");
        return 1;
    }
    // SAFETY: this is the process entry point/main thread. AppKit runs its
    // own isolated loop and all rendering callbacks stay on that thread.
    unsafe { aa_ui_run(preview) }
}
