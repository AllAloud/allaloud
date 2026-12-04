//! Offline inventory from the exhaustive semantic route policy and actual
//! binding resolution. No native authority or physical qualification implied.
use okur_core::command::{migration::migration_commands, registered_static_command};
use okur_core::input::{KeyEvent, Modifiers};
use okur_runtime::command_profile::{CommandProfile, ProfilePreset, ReaderMode};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let presets = [
        ProfilePreset::CompatibilityDesktop,
        ProfilePreset::CompatibilityLaptop,
        ProfilePreset::NvdaStyleDesktopCandidate,
        ProfilePreset::NvdaStyleLaptopCandidate,
        ProfilePreset::MacNativeCandidate,
    ];
    let mut by_command: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for preset in presets {
        let profile = CommandProfile::preset(1, 1, preset, Vec::new())
            .map_err(|error| format!("{preset:?}: {error:?}"))?;
        for key in profile.inventory_keys() {
            for bits in 0..128 {
                let has = |bit| bits & (1 << bit) != 0;
                let modifiers = Modifiers {
                    ctrl: has(0),
                    alt: has(1),
                    shift: has(2),
                    win: has(3),
                    insert: has(4),
                    caps_lock: has(5),
                    scroll_lock: has(6),
                };
                let event = KeyEvent::new(key, modifiers, true);
                // Native and browse resolution are separate; explicit
                // commands may resolve in both without being executable.
                for mode in [ReaderMode::NativeFocus, ReaderMode::BrowseDocument] {
                    if let Some(command) = profile.preview_binding(&event, mode, None) {
                        by_command
                            .entry(format!("{command:?}"))
                            .or_default()
                            .entry(format!("{preset:?}"))
                            .or_default()
                            .insert(format!("{mode:?}: {}", event.chord()));
                    }
                }
            }
        }
    }
    let rows: Vec<_> = migration_commands()
        .into_iter()
        .map(|command| {
            use okur_core::command::migration::SharedRoute as R;
            let plan = command.migration_plan();
            let id = format!("{command:?}");
            let family = id.split('(').next().unwrap_or_default();
            let route = format!("{:?}", plan.route);
            let live = match plan.route {
                R::ScalarFocus => "partial gated pilot; no native qualification",
                R::ExplicitActivation => "explicit gated pilot; no native qualification",
                R::LocalBypass => "local gated control; no native qualification",
                _ => "legacy-only live; not enabled",
            };
            json!({
                "command": id, "family": family,
                "class": format!("{:?}", plan.class),
                "shared_route": route,
                "live_status": live,
                "dependency": plan.dependency,
            "output_policy_intent": command.output_policy_intent().map(|intent| format!("{intent:?}")),
                "static_binding_eligible": registered_static_command(&command).is_some(),
                "profile_bindings": by_command.remove(&id).unwrap_or_default(),
                "physical_qualification": "not-run",
            })
        })
        .collect();
    if !by_command.is_empty() {
        return Err("resolved binding missing from inventory".into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "schema": 1, "scope": "Inherited semantic command families and valid finite parameter values; empty strings represent dynamic payload families",
            "binding_note": "Resolved logical bindings only; no OS conflict, native route, complete legacy behavior, or acoustic qualification inferred",
            "commands": rows,
        }))?
    );
    Ok(())
}
