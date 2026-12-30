//! Semantic AT-SPI2 application actions (`ApplicationActions`) for Linux,
//! backed directly by [`crate::atspi_bus::AtspiBusClient`] with pre-read
//! sensitivity and PID-incarnation verification.

use std::sync::mpsc::{self, SyncSender};
use std::thread;

use allaloud_core::actions::ApplicationActions;
use allaloud_core::aom::{AomNode, UNIQUE_ID_ATTR};
use allaloud_core::event::{AccessibilityEvent, TextContext};
use allaloud_linux_model::privacy::AtspiSensitivity;
use allaloud_runtime::events::EventSink;

use crate::atspi_bus::{ActionOutcome, AtspiBusClient};
use crate::events::{DriverShared, PageObjects};

enum ActionRequest {
    Focus(String, String, u32, u64),
    Activate(String, String, u32, u64),
    SetCaret(usize),
    ReadCaret,
}

/// Semantic Linux actions worker using AT-SPI2 D-Bus interfaces directly.
pub struct LinuxActions {
    objects: PageObjects,
    shared: DriverShared,
    worker: Option<SyncSender<ActionRequest>>,
    keys: Option<crate::keyboard::X11KeySender>,
}

impl LinuxActions {
    pub fn new(objects: PageObjects, shared: DriverShared, sink: EventSink) -> Self {
        let (tx, rx) = mpsc::sync_channel::<ActionRequest>(64);
        let worker_shared = shared.clone();
        let spawned = thread::Builder::new()
            .name("allaloud-linux-actions".into())
            .spawn(move || {
                let Ok(mut bus) = AtspiBusClient::connect() else {
                    tracing::warn!("Linux actions: AT-SPI2 bus unavailable");
                    return;
                };
                for req in rx {
                    match req {
                        ActionRequest::Focus(dest, path, pid, epoch) => {
                            let outcome = bus.grab_focus(&dest, &path, pid, epoch);
                            if matches!(outcome, ActionOutcome::Uncertain(_)) {
                                let _ = bus.reconnect();
                            }
                        }
                        ActionRequest::Activate(dest, path, pid, epoch) => {
                            let outcome = bus.do_action(&dest, &path, pid, epoch, 0);
                            if matches!(outcome, ActionOutcome::Uncertain(_)) {
                                let _ = bus.reconnect();
                            }
                        }
                        ActionRequest::SetCaret(offset) => {
                            let target = worker_shared.focused.lock().ok().and_then(|g| g.clone());
                            let (Some(target), Ok(off_i32)) = (target, i32::try_from(offset))
                            else {
                                continue;
                            };
                            if target.sensitivity.should_withhold_content() {
                                continue;
                            }
                            let _ = bus.set_caret_offset(
                                &target.bus_name,
                                &target.object_path,
                                target.pid,
                                target.launch_epoch_ms,
                                off_i32,
                            );
                        }
                        ActionRequest::ReadCaret => {
                            let target = worker_shared.focused.lock().ok().and_then(|g| g.clone());
                            let Some(target) = target else {
                                continue;
                            };
                            if target.sensitivity != AtspiSensitivity::Ordinary {
                                continue;
                            }
                            if let Ok(snap) = bus.inspect_object_pre_read(
                                &target.bus_name,
                                &target.object_path,
                                target.pid,
                                target.launch_epoch_ms,
                            ) {
                                if snap.sensitivity == AtspiSensitivity::Ordinary {
                                    if let Some(text) = snap.text {
                                        let caret = snap
                                            .caret_offset
                                            .unwrap_or(0)
                                            .min(text.chars().count());
                                        let ctx = TextContext {
                                            text,
                                            caret,
                                            selection: snap.selection,
                                            font: None,
                                            word: None,
                                            misspelled: Vec::new(),
                                            structure: None,
                                            line: None,
                                        };
                                        if !sink.send(AccessibilityEvent::TextContext(ctx)) {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            })
            .ok()
            .map(|_| tx);

        Self {
            objects,
            shared,
            worker: spawned,
            keys: None,
        }
    }

    pub fn with_keys(mut self, keys: crate::keyboard::X11KeySender) -> Self {
        self.keys = Some(keys);
        self
    }

    fn resolve_node(&self, node: &AomNode) -> Option<(String, String, u32, u64)> {
        let id: i32 = node.attributes.get(UNIQUE_ID_ATTR)?.parse().ok()?;
        let guard = self.objects.lock().ok()?;
        guard.by_id.get(&id).cloned()
    }
}

impl ApplicationActions for LinuxActions {
    fn focus(&self, node: &AomNode) -> bool {
        let (Some(worker), Some((b, p, pid, epoch))) =
            (self.worker.as_ref(), self.resolve_node(node))
        else {
            return false;
        };
        worker
            .try_send(ActionRequest::Focus(b, p, pid, epoch))
            .is_ok()
    }

    fn activate(&self, node: &AomNode) -> bool {
        let (Some(worker), Some((b, p, pid, epoch))) =
            (self.worker.as_ref(), self.resolve_node(node))
        else {
            return false;
        };
        worker
            .try_send(ActionRequest::Activate(b, p, pid, epoch))
            .is_ok()
    }

    fn look_for_dialog_focus(&self, title: &str) -> bool {
        if let Ok(mut guard) = self.shared.dialog_focus.lock() {
            *guard = Some(title.to_owned());
            true
        } else {
            false
        }
    }

    fn presses_keys(&self) -> bool {
        self.keys
            .as_ref()
            .is_some_and(crate::keyboard::X11KeySender::can_press)
    }

    fn press_again(&self, events: &[allaloud_core::input::KeyEvent]) -> bool {
        self.keys
            .as_ref()
            .is_some_and(|keys| keys.press_again(events))
    }

    fn press(&self, chord: &[allaloud_core::Key]) -> bool {
        self.keys.as_ref().is_some_and(|keys| keys.press(chord))
    }

    fn move_caret(&self, _context: &TextContext, offset: usize) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.try_send(ActionRequest::SetCaret(offset)).is_ok())
    }

    fn read_at_caret(&self, _before: Option<&TextContext>, _in_page: bool) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.try_send(ActionRequest::ReadCaret).is_ok())
    }
}
