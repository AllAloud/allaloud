//! Isolated Windows native Settings Preview surface built on the single
//! canonical `CanonicalSettingsController` (`okur-runtime`), real Windows
//! OneCore/SAPI 5 offline voice catalog (`okur-windows`), and the existing
//! native Win32 `#32770` `okur-ui.exe` helper over `ToUi`/`FromUi` JSON lines.
//!
//! Never opens or alters a user's live settings profile, never activates a
//! live screen reader, and strictly refuses unmarked profile directories.

use okur_core::settings::multilingual::{Language as ConfigLanguage, Provider};
use okur_runtime::lifecycle::SessionOwnerRegistry;
use okur_runtime::settings_controller::{
    CanonicalIsolatedProfile, CanonicalSettingsController, RuntimeReadinessSummary,
    RuntimeSessionControlState, SingleOwnerTestSessionControl,
};
use okur_runtime::speech::multilingual::{Availability, OwnedCatalogVoice};
use okur_ui_model::{decode, encode, FromUi, ToUi, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn enumerate_windows_catalog() -> (Provider, Vec<OwnedCatalogVoice>) {
    if let Ok(oc) = okur_windows::tts::enumerate_onecore_catalog() {
        if oc.iter().any(OwnedCatalogVoice::is_verified_local) {
            return (Provider::WindowsOneCore, oc);
        }
    }
    let s5 = okur_windows::tts::enumerate_sapi5_catalog().unwrap_or_default();
    (Provider::WindowsSapi5, s5)
}

fn build_windows_readiness(
    provider: Provider,
    catalog: &[OwnedCatalogVoice],
    remote_blocked: usize,
    persistent: bool,
) -> RuntimeReadinessSummary {
    let local_total = catalog.iter().filter(|v| v.is_verified_local()).count();
    let en = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English)
        })
        .count();
    let he = catalog
        .iter()
        .filter(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Hebrew))
        .count();
    let ru = catalog
        .iter()
        .filter(|v| {
            v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::Russian)
        })
        .count();
    RuntimeReadinessSummary {
        mode_summary: if persistent {
            "Isolated persistent preview — live reader inactive; changes write only to the marked preview folder."
                .into()
        } else {
            "In-memory settings preview — live reader inactive; changes discard on close.".into()
        },
        permissions_and_voices: format!(
            "Provider: {}. Verified offline voices: {local_total} (EN {en}, HE {he}, RU {ru}); online-only blocked: {remote_blocked}.",
            provider.key()
        ),
        shortcuts_and_recovery:
            "Shortcuts: Tab/Shift+Tab navigate, Space toggle, Enter Done, Esc Cancel. Narrator/NVDA/JAWS stay active for independent recovery."
                .into(),
        unsupported_notice:
            "Disabled in preview: global keyboard hook, SPI screen-reader flag, auto-start, UIAccess elevation, and online Edge/Natural voices."
                .into(),
    }
}

fn find_okur_ui_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sibling = exe.with_file_name("okur-ui.exe");
    sibling.is_file().then_some(sibling)
}

/// Run the interactive native Win32 `#32770` Settings Preview dialog using
/// `okur-ui.exe` and an explicit marker-guarded isolated profile (or in-memory).
pub(crate) fn run_interactive(isolated_new: Option<&str>, isolated_reopen: Option<&str>) -> i32 {
    let profile = match (isolated_new, isolated_reopen) {
        (Some(_), Some(_)) => {
            eprintln!(
                "Provide at most one of --isolated-profile-new or --isolated-profile-reopen."
            );
            return 2;
        }
        (Some(dir), None) => match CanonicalIsolatedProfile::create(Path::new(dir)) {
            Ok(p) => Some(p),
            Err(err) => {
                eprintln!("Refused isolated profile creation: {err}");
                return 2;
            }
        },
        (None, Some(dir)) => match CanonicalIsolatedProfile::reopen(Path::new(dir)) {
            Ok(p) => Some(p),
            Err(err) => {
                eprintln!("Refused isolated profile reopen: {err}");
                return 2;
            }
        },
        (None, None) => None,
    };

    let Some(ui_exe) = find_okur_ui_exe() else {
        eprintln!("Native okur-ui.exe helper not found next to okur.exe.");
        return 1;
    };

    let (provider, catalog) = enumerate_windows_catalog();
    let remote_blocked = okur_windows::tts::enumerate_sapi5_catalog()
        .unwrap_or_default()
        .into_iter()
        .filter(|v| v.availability == Availability::RemoteOnly)
        .count();
    let readiness = build_windows_readiness(provider, &catalog, remote_blocked, profile.is_some());
    let owner_reg = SessionOwnerRegistry::new();
    let rt_ctrl = SingleOwnerTestSessionControl::new("Windows isolated preview", owner_reg);
    let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
        provider,
        catalog,
        profile,
        Some(readiness),
        Some(Box::new(rt_ctrl)),
    );
    let Some(initial_show) = ctrl.open() else {
        return 1;
    };

    let mut child = match Command::new(&ui_exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            eprintln!("Failed to launch native okur-ui.exe: {err}");
            return 1;
        }
    };

    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return 1;
    };

    let send_msg = |writer: &mut std::process::ChildStdin, msg: &ToUi| -> bool {
        let Ok(json) = encode(msg) else {
            return false;
        };
        writeln!(writer, "{json}")
            .and_then(|()| writer.flush())
            .is_ok()
    };

    if !send_msg(&mut stdin, &initial_show) {
        let _ = child.kill();
        let _ = child.wait();
        return 1;
    }

    let reader = BufReader::new(stdout);
    for line in reader.lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(ev) = decode::<FromUi>(&line) else {
            continue;
        };
        if matches!(&ev, FromUi::DialogClosed { .. }) {
            let _ = ctrl.event(&ev);
            break;
        }
        let responses = ctrl.event(&ev);
        let mut closed = false;
        for resp in responses {
            if matches!(resp, ToUi::DialogClose { .. }) {
                closed = true;
            }
            if !send_msg(&mut stdin, &resp) {
                closed = true;
                break;
            }
        }
        if closed {
            break;
        }
    }

    drop(stdin);
    let _ = child.wait();
    0
}

/// Safe, zero-audio, zero-hook Windows Settings integration check:
/// enumerates real Windows OneCore/SAPI 5 offline voices, verifies remote-only
/// Edge/Natural voices are blocked, exercises full create -> modify -> apply ->
/// reload -> cancel -> reset -> simultaneous-owner refusal -> unmarked refusal
/// -> corrupt non-clobber persistence, and validates Win32 `ToUi` encoding.
pub(crate) fn run_headless_check() -> i32 {
    let (provider, catalog) = enumerate_windows_catalog();
    let local_count = catalog.iter().filter(|v| v.is_verified_local()).count();
    let remote_blocked = okur_windows::tts::enumerate_sapi5_catalog()
        .unwrap_or_default()
        .into_iter()
        .filter(|v| v.availability == Availability::RemoteOnly)
        .count();
    let readiness = build_windows_readiness(provider, &catalog, remote_blocked, true);

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let Ok(tmp_root) = std::env::temp_dir().canonicalize() else {
        return 1;
    };
    let dir = tmp_root.join(format!(
        "allaloud-win-settings-check-{}-{stamp}",
        std::process::id()
    ));
    let unmarked = tmp_root.join(format!(
        "allaloud-win-settings-unmarked-{}-{stamp}",
        std::process::id()
    ));

    let mut wire_ok = false;
    let mut readiness_ok = false;
    let mut runtime_control_ok = false;
    let mut persist_ok = false;
    let mut cancel_ok = false;
    let mut reset_ok = false;
    let mut simultaneous_refused = false;
    let mut unmarked_refused = false;
    let mut corrupt_preserved = false;

    if std::fs::create_dir(&unmarked).is_ok() {
        let _ = std::fs::write(unmarked.join("settings.toml"), "[voice]\nrate = 1\n");
        unmarked_refused = CanonicalIsolatedProfile::reopen(&unmarked).is_err();
        let _ = std::fs::remove_dir_all(&unmarked);
    }

    if let Ok(profile) = CanonicalIsolatedProfile::create(&dir) {
        simultaneous_refused = CanonicalIsolatedProfile::reopen(&dir).is_err();
        let owner_reg = SessionOwnerRegistry::new();
        let rt_ctrl =
            SingleOwnerTestSessionControl::new("Windows headless check", owner_reg.clone());
        let mut ctrl = CanonicalSettingsController::with_readiness_and_control(
            provider,
            catalog.clone(),
            Some(profile),
            Some(readiness),
            Some(Box::new(rt_ctrl)),
        );
        if let Some(show) = ctrl.open() {
            if let ToUi::DialogShow { dialog } = &show {
                readiness_ok = dialog.controls.iter().any(|c| c.id == "readiness.mode")
                    && dialog.controls.iter().any(|c| c.id == "readiness.recovery")
                    && dialog
                        .controls
                        .iter()
                        .any(|c| c.id == "runtime.emergency_stop");
            }
            wire_ok = encode(&show).is_ok();
            let starts_off = ctrl.runtime_state() == Some(RuntimeSessionControlState::Inactive)
                && !owner_reg.is_owned();
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.start_test_session".into(),
            });
            let active_owned =
                ctrl.runtime_state().is_some_and(|s| s.is_active()) && owner_reg.is_owned();
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.stop_session".into(),
            });
            let stopped_released = ctrl.runtime_state()
                == Some(RuntimeSessionControlState::StoppedCleanly)
                && !owner_reg.is_owned();
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.start_test_session".into(),
            });
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "runtime.emergency_stop".into(),
            });
            let emergency_released = ctrl.runtime_state()
                == Some(RuntimeSessionControlState::EmergencyStopped)
                && !owner_reg.is_owned();
            runtime_control_ok =
                starts_off && active_owned && stopped_released && emergency_released;
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.rate".into(),
                value: Value::Number(3),
            });
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.volume".into(),
                value: Value::Number(74),
            });
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.multilingual.mode".into(),
                value: Value::Selected(2),
            });
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.multilingual.en_voice".into(),
                value: Value::Selected(1),
            });
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 1,
                control: "apply".into(),
            });
        }
        drop(ctrl);

        if let Ok(reopened) = CanonicalIsolatedProfile::reopen(&dir) {
            let mut ctrl =
                CanonicalSettingsController::new(provider, catalog.clone(), Some(reopened));
            persist_ok = ctrl.committed().voice.rate == 3
                && ctrl.committed().voice.volume == 74
                && ctrl.committed().voice.multilingual.is_some();
            let _ = ctrl.open();
            let _ = ctrl.event(&FromUi::DialogChanged {
                id: 1,
                control: "voice.rate".into(),
                value: Value::Number(-9),
            });
            let _ = ctrl.event(&FromUi::DialogClosed { id: 1 });
            cancel_ok = ctrl.committed().voice.rate == 3 && ctrl.draft().voice.rate == 3;
            let _ = ctrl.open();
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 2,
                control: "reset_defaults".into(),
            });
            let _ = ctrl.event(&FromUi::DialogPressed {
                id: 2,
                control: "apply".into(),
            });
            reset_ok = ctrl.committed().voice.rate == 0 && ctrl.committed().voice.volume == 100;
        }

        if std::fs::write(dir.join("settings.toml"), "[voice\nrate = ???").is_ok() {
            if let Ok(reopened) = CanonicalIsolatedProfile::reopen(&dir) {
                let mut ctrl = CanonicalSettingsController::new(provider, catalog, Some(reopened));
                let _ = ctrl.open();
                let _ = ctrl.event(&FromUi::DialogChanged {
                    id: 1,
                    control: "voice.rate".into(),
                    value: Value::Number(-4),
                });
                let _ = ctrl.event(&FromUi::DialogPressed {
                    id: 1,
                    control: "apply".into(),
                });
                corrupt_preserved = std::fs::read_to_string(dir.join("settings.toml"))
                    .is_ok_and(|s| s == "[voice\nrate = ???");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);

    let passed = local_count > 0
        && wire_ok
        && readiness_ok
        && runtime_control_ok
        && persist_ok
        && cancel_ok
        && reset_ok
        && simultaneous_refused
        && unmarked_refused
        && corrupt_preserved;
    println!(
        r#"{{"event":"windows_settings_headless_check","passed":{passed},"provider":"{}","local_voices":{local_count},"sapi5_remote_only_blocked":{remote_blocked},"wire_ok":{wire_ok},"readiness_ok":{readiness_ok},"runtime_control_ok":{runtime_control_ok},"persist_ok":{persist_ok},"cancel_ok":{cancel_ok},"reset_ok":{reset_ok},"simultaneous_refused":{simultaneous_refused},"unmarked_refused":{unmarked_refused},"corrupt_preserved":{corrupt_preserved}}}"#,
        provider.key()
    );
    if passed {
        0
    } else {
        1
    }
}
