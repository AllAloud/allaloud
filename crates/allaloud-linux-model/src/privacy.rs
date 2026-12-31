//! Portable two-phase AT-SPI2 pre-read sensitivity classifier.
//!
//! AllAloud requires classifying every AT-SPI2 object from non-content metadata
//! (`GetRole`, `GetRoleName` when unmapped, `GetState`, and non-value object
//! attributes such as `text-input-type` / `input-type`) **before** invoking any
//! content-bearing getter (`Name`, `Description`, `Text.GetText`,
//! `Text.GetTextAtOffset`, `Value.CurrentValue`, or forwarding `TextChanged`
//! `any_data`).
//!
//! Any unreadable, missing, or defunct role/state metadata fails closed to
//! [`AtspiSensitivity::Unknown`], which withholds all content reads and revokes
//! keyboard capture fail-open.

use std::collections::BTreeMap;

use crate::page::state;

/// AT-SPI2 `AtspiRole::PasswordText` numeric constant (`atspi-constants.h`).
pub const ATSPI_ROLE_PASSWORD_TEXT: u32 = 40;

/// Pre-read sensitivity decision for an AT-SPI2 object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtspiSensitivity {
    /// Positively verified non-password, live, non-defunct ordinary control.
    Ordinary,
    /// Positively identified password or protected credential input.
    Protected,
    /// Unreadable role/state, defunct object, or ambiguous metadata — MUST fail
    /// closed for content reads and fail open for ordinary keyboard input.
    Unknown,
}

impl AtspiSensitivity {
    /// Whether content-bearing getters (`Name`, `Description`, `Text`, `Value`,
    /// selection/caret text, or `TextChanged` deltas) MUST be withheld.
    pub const fn should_withhold_content(self) -> bool {
        !matches!(self, Self::Ordinary)
    }
}

/// Whether `role_num` / `role_name` identifies an AT-SPI2 password field.
pub fn is_password_role(role_num: Option<u32>, role_name: Option<&str>) -> bool {
    if role_num == Some(ATSPI_ROLE_PASSWORD_TEXT) {
        return true;
    }
    role_name
        .map(str::trim)
        .is_some_and(|name| name.eq_ignore_ascii_case("password text"))
}

/// Stable public AT-SPI2 2.56.2 role enumeration (atspi-constants.h,
/// https://gnome.pages.gitlab.gnome.org/at-spi2-core/libatspi/enum.Role.html). Use numeric
/// metadata for recognized roles; WebKitGTK can return empty role names and
/// its GetRoleName call can disconnect the renderer on a table header.
pub fn canonical_role_name(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "invalid",
        1 => "accelerator label",
        2 => "alert",
        3 => "animation",
        4 => "arrow",
        5 => "calendar",
        6 => "canvas",
        7 => "check box",
        8 => "check menu item",
        9 => "color chooser",
        10 => "column header",
        11 => "combo box",
        12 => "date editor",
        13 => "desktop icon",
        14 => "desktop frame",
        15 => "dial",
        16 => "dialog",
        17 => "directory pane",
        18 => "drawing area",
        19 => "file chooser",
        20 => "filler",
        21 => "focus traversable",
        22 => "font chooser",
        23 => "frame",
        24 => "glass pane",
        25 => "html container",
        26 => "icon",
        27 => "image",
        28 => "internal frame",
        29 => "label",
        30 => "layered pane",
        31 => "list",
        32 => "list item",
        33 => "menu",
        34 => "menu bar",
        35 => "menu item",
        36 => "option pane",
        37 => "page tab",
        38 => "page tab list",
        39 => "panel",
        40 => "password text",
        41 => "popup menu",
        42 => "progress bar",
        43 => "push button",
        44 => "radio button",
        45 => "radio menu item",
        46 => "root pane",
        47 => "row header",
        48 => "scroll bar",
        49 => "scroll pane",
        50 => "separator",
        51 => "slider",
        52 => "spin button",
        53 => "split pane",
        54 => "status bar",
        55 => "table",
        56 => "table cell",
        57 => "table column header",
        58 => "table row header",
        59 => "tearoff menu item",
        60 => "terminal",
        61 => "text",
        62 => "toggle button",
        63 => "tool bar",
        64 => "tool tip",
        65 => "tree",
        66 => "tree table",
        67 => "unknown",
        68 => "viewport",
        69 => "window",
        70 => "extended",
        71 => "header",
        72 => "footer",
        73 => "paragraph",
        74 => "ruler",
        75 => "application",
        76 => "autocomplete",
        77 => "editbar",
        78 => "embedded",
        79 => "entry",
        80 => "chart",
        81 => "caption",
        82 => "document frame",
        83 => "heading",
        84 => "page",
        85 => "section",
        86 => "redundant object",
        87 => "form",
        88 => "link",
        89 => "input method window",
        90 => "table row",
        91 => "tree item",
        92 => "document spreadsheet",
        93 => "document presentation",
        94 => "document text",
        95 => "document web",
        96 => "document email",
        97 => "comment",
        98 => "list box",
        99 => "grouping",
        100 => "image map",
        101 => "notification",
        102 => "info bar",
        103 => "level bar",
        104 => "title bar",
        105 => "block quote",
        106 => "audio",
        107 => "video",
        108 => "definition",
        109 => "article",
        110 => "landmark",
        111 => "log",
        112 => "marquee",
        113 => "math",
        114 => "rating",
        115 => "timer",
        116 => "static",
        117 => "math fraction",
        118 => "math root",
        119 => "subscript",
        120 => "superscript",
        121 => "description list",
        122 => "description term",
        123 => "description value",
        124 => "footnote",
        125 => "content deletion",
        126 => "content insertion",
        127 => "mark",
        128 => "suggestion",
        129 => "push button menu",
        130 => "switch",
        _ => return None,
    })
}

/// A known numeric role must never invoke the provider's potentially failing
/// role-name getter. Fall back only for a genuinely unrecognized numeric code.
pub fn resolve_role_name(
    role: Option<u32>,
    fallback: impl FnOnce() -> Option<String>,
) -> Option<String> {
    role.and_then(canonical_role_name)
        .map(str::to_owned)
        .or_else(fallback)
}

/// Whether an object role could represent an editable/text input whose object
/// attributes (`text-input-type`, `input-type`, `protected`) should be checked
/// in Phase 1 before reading any text/value.
pub fn should_check_privacy_attributes(role_num: Option<u32>, role_name: Option<&str>) -> bool {
    // Authoritative public enum: 79 = Entry, 52 = SpinButton, 60 = Terminal,
    // 94/95/96 = document text/web/email, 87 = Form. Unknown roles fail closed.
    if matches!(
        role_num,
        Some(0 | 11 | 40 | 52 | 60 | 61 | 67 | 70 | 76 | 77 | 79 | 82 | 87 | 94 | 95 | 96) | None
    ) {
        return true;
    }
    let Some(name) = role_name.map(str::trim) else {
        return false;
    };
    name.is_empty()
        || name.eq_ignore_ascii_case("entry")
        || name.eq_ignore_ascii_case("text")
        || name.eq_ignore_ascii_case("password text")
        || name.eq_ignore_ascii_case("combo box")
        || name.eq_ignore_ascii_case("spin button")
        || name.eq_ignore_ascii_case("terminal")
        || name.eq_ignore_ascii_case("unknown")
}

/// Inspect non-value AT-SPI2 object attributes (`Accessible.GetAttributes`) for
/// toolkit/browser password or protected-input annotations.
pub fn attributes_indicate_protected(attributes: &BTreeMap<String, String>) -> bool {
    for (k, v) in attributes {
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().to_ascii_lowercase();
        match key.as_str() {
            "text-input-type" | "input-type" | "type" | "purpose" => {
                if val == "password" || val == "pin" {
                    return true;
                }
            }
            "is-password" | "protected" | "password" => {
                if val == "true" || val == "1" || val == "yes" {
                    return true;
                }
            }
            "visibility" if val == "false" || val == "0" => {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Classify an AT-SPI2 object strictly from Phase 1 non-content metadata.
///
/// Rules:
/// 1. Password role (`40` / `"password text"`) -> [`AtspiSensitivity::Protected`].
/// 2. Protected object attribute (`text-input-type=password`, `input-type=password`,
///    `purpose=password|pin`, `protected=true`, `visibility=false`) -> [`AtspiSensitivity::Protected`].
/// 3. Failed `GetState` read (`state_bits == None`) or `ATSPI_STATE_DEFUNCT` -> [`AtspiSensitivity::Unknown`].
/// 4. Missing/invalid role (`role_num` absent or `0`, and empty `role_name`) -> [`AtspiSensitivity::Unknown`].
/// 5. Otherwise -> [`AtspiSensitivity::Ordinary`].
pub fn classify_atspi_pre_read(
    role_num: Option<u32>,
    role_name: Option<&str>,
    state_bits: Option<u64>,
    attributes: Option<&BTreeMap<String, String>>,
) -> AtspiSensitivity {
    if is_password_role(role_num, role_name) {
        return AtspiSensitivity::Protected;
    }
    if attributes.is_some_and(attributes_indicate_protected) {
        return AtspiSensitivity::Protected;
    }
    let Some(bits) = state_bits else {
        return AtspiSensitivity::Unknown;
    };
    let defunct_mask = 1u64.checked_shl(state::DEFUNCT).unwrap_or(0);
    if (bits & defunct_mask) != 0 {
        return AtspiSensitivity::Unknown;
    }
    let has_valid_num = role_num
        .and_then(canonical_role_name)
        .is_some_and(|n| !matches!(n, "invalid" | "unknown" | "extended"));
    let has_valid_name = role_name.is_some_and(|s| {
        !s.trim().is_empty()
            && !matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "invalid" | "unknown" | "extended"
            )
    });
    if !has_valid_num && !has_valid_name {
        return AtspiSensitivity::Unknown;
    }
    if (should_check_privacy_attributes(role_num, role_name)
        || bits & (1u64 << state::EDITABLE) != 0)
        && attributes.is_none()
    {
        return AtspiSensitivity::Unknown;
    }
    AtspiSensitivity::Ordinary
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    #[test]
    fn official_role_numbers_and_empty_provider_names_are_unambiguous() {
        assert_eq!(canonical_role_name(83), Some("heading"));
        assert_eq!(canonical_role_name(95), Some("document web"));
        assert_eq!(canonical_role_name(55), Some("table"));
        assert_eq!(canonical_role_name(10), Some("column header"));
        assert_eq!(canonical_role_name(79), Some("entry"));
        assert_eq!(canonical_role_name(91), Some("tree item"));
        assert!(should_check_privacy_attributes(Some(79), Some("")));
        assert_eq!(
            classify_atspi_pre_read(Some(40), None, Some(0), None),
            AtspiSensitivity::Protected
        );
        assert_eq!(
            classify_atspi_pre_read(Some(79), Some("entry"), Some(0), None),
            AtspiSensitivity::Unknown
        );
        assert_eq!(
            classify_atspi_pre_read(Some(67), Some("unknown"), Some(0), None),
            AtspiSensitivity::Unknown
        );
        assert_eq!(
            classify_atspi_pre_read(Some(83), Some("heading"), Some(0), None),
            AtspiSensitivity::Ordinary
        );
    }

    #[test]
    fn known_numeric_role_bypasses_empty_or_disconnected_name_getter() {
        let calls = std::cell::Cell::new(0);
        for (code, name) in [
            (10, "column header"),
            (83, "heading"),
            (95, "document web"),
            (55, "table"),
            (79, "entry"),
            (40, "password text"),
        ] {
            let actual = resolve_role_name(Some(code), || {
                calls.set(calls.get() + 1);
                None
            });
            assert_eq!(actual.as_deref(), Some(name));
        }
        assert_eq!(
            calls.get(),
            0,
            "WebKitGTK's failing getter must never be called for known numeric roles"
        );
        assert_eq!(
            resolve_role_name(Some(999), || {
                calls.set(calls.get() + 1);
                None
            }),
            None
        );
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn password_role_and_attributes_fail_closed() {
        assert_eq!(
            classify_atspi_pre_read(Some(ATSPI_ROLE_PASSWORD_TEXT), None, Some(1 << 12), None),
            AtspiSensitivity::Protected
        );
        assert_eq!(
            classify_atspi_pre_read(Some(0), Some("password text"), Some(1 << 12), None),
            AtspiSensitivity::Protected
        );
        let mut attrs = BTreeMap::new();
        attrs.insert("text-input-type".into(), "password".into());
        assert_eq!(
            classify_atspi_pre_read(Some(79), Some("entry"), Some(1 << 12), Some(&attrs)),
            AtspiSensitivity::Protected
        );
        let mut pin_attrs = BTreeMap::new();
        pin_attrs.insert("purpose".into(), "pin".into());
        assert_eq!(
            classify_atspi_pre_read(Some(79), Some("entry"), Some(1 << 12), Some(&pin_attrs)),
            AtspiSensitivity::Protected
        );
    }

    #[test]
    fn unreadable_role_state_or_defunct_never_degrade_to_ordinary() {
        assert_eq!(
            classify_atspi_pre_read(Some(79), Some("entry"), None, None),
            AtspiSensitivity::Unknown
        );
        assert_eq!(
            classify_atspi_pre_read(None, None, Some(1 << 12), None),
            AtspiSensitivity::Unknown
        );
        assert_eq!(
            classify_atspi_pre_read(Some(0), Some(""), Some(1 << 12), None),
            AtspiSensitivity::Unknown
        );
        let defunct = 1u64 << state::DEFUNCT;
        assert_eq!(
            classify_atspi_pre_read(Some(79), Some("entry"), Some(defunct), None),
            AtspiSensitivity::Unknown
        );
    }

    #[test]
    fn ordinary_live_control_is_admitted_and_seven_getters_stay_zero_when_protected() {
        struct InstrumentedAtspiNode {
            role_num: Option<u32>,
            role_name: Option<&'static str>,
            state_bits: Option<u64>,
            attrs: BTreeMap<String, String>,
            name_calls: AtomicU64,
            desc_calls: AtomicU64,
            text_calls: AtomicU64,
            value_calls: AtomicU64,
            caret_calls: AtomicU64,
            selection_calls: AtomicU64,
            delta_calls: AtomicU64,
        }

        impl InstrumentedAtspiNode {
            fn read_guarded(&self) -> (AtspiSensitivity, Option<&'static str>) {
                let attrs = should_check_privacy_attributes(self.role_num, self.role_name)
                    .then_some(&self.attrs);
                let sens =
                    classify_atspi_pre_read(self.role_num, self.role_name, self.state_bits, attrs);
                if sens.should_withhold_content() {
                    return (sens, None);
                }
                self.name_calls.fetch_add(1, Ordering::Relaxed);
                self.desc_calls.fetch_add(1, Ordering::Relaxed);
                self.text_calls.fetch_add(1, Ordering::Relaxed);
                self.value_calls.fetch_add(1, Ordering::Relaxed);
                self.caret_calls.fetch_add(1, Ordering::Relaxed);
                self.selection_calls.fetch_add(1, Ordering::Relaxed);
                self.delta_calls.fetch_add(1, Ordering::Relaxed);
                (sens, Some("ordinary-content"))
            }

            fn total_sensitive_calls(&self) -> u64 {
                self.name_calls.load(Ordering::Relaxed)
                    + self.desc_calls.load(Ordering::Relaxed)
                    + self.text_calls.load(Ordering::Relaxed)
                    + self.value_calls.load(Ordering::Relaxed)
                    + self.caret_calls.load(Ordering::Relaxed)
                    + self.selection_calls.load(Ordering::Relaxed)
                    + self.delta_calls.load(Ordering::Relaxed)
            }
        }

        let pw = InstrumentedAtspiNode {
            role_num: Some(ATSPI_ROLE_PASSWORD_TEXT),
            role_name: Some("password text"),
            state_bits: Some(1 << state::FOCUSED),
            attrs: BTreeMap::new(),
            name_calls: AtomicU64::new(0),
            desc_calls: AtomicU64::new(0),
            text_calls: AtomicU64::new(0),
            value_calls: AtomicU64::new(0),
            caret_calls: AtomicU64::new(0),
            selection_calls: AtomicU64::new(0),
            delta_calls: AtomicU64::new(0),
        };
        assert_eq!(pw.read_guarded(), (AtspiSensitivity::Protected, None));
        assert_eq!(pw.total_sensitive_calls(), 0);

        let unknown = InstrumentedAtspiNode {
            role_num: Some(79),
            role_name: Some("entry"),
            state_bits: None,
            attrs: BTreeMap::new(),
            name_calls: AtomicU64::new(0),
            desc_calls: AtomicU64::new(0),
            text_calls: AtomicU64::new(0),
            value_calls: AtomicU64::new(0),
            caret_calls: AtomicU64::new(0),
            selection_calls: AtomicU64::new(0),
            delta_calls: AtomicU64::new(0),
        };
        assert_eq!(unknown.read_guarded(), (AtspiSensitivity::Unknown, None));
        assert_eq!(unknown.total_sensitive_calls(), 0);

        let ordinary = InstrumentedAtspiNode {
            role_num: Some(79),
            role_name: Some("entry"),
            state_bits: Some((1 << state::FOCUSED) | (1 << state::ENABLED)),
            attrs: BTreeMap::new(),
            name_calls: AtomicU64::new(0),
            desc_calls: AtomicU64::new(0),
            text_calls: AtomicU64::new(0),
            value_calls: AtomicU64::new(0),
            caret_calls: AtomicU64::new(0),
            selection_calls: AtomicU64::new(0),
            delta_calls: AtomicU64::new(0),
        };
        assert_eq!(
            ordinary.read_guarded(),
            (AtspiSensitivity::Ordinary, Some("ordinary-content"))
        );
        assert_eq!(ordinary.total_sensitive_calls(), 7);
    }
}
