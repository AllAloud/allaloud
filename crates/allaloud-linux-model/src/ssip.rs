//! speech-dispatcher's protocol (SSIP, its `doc/ssip.texi`): the scales AllAloud's voice settings are
//! given in, the text of a message, and the lines the server answers with. A text protocol over
//! a Unix socket: commands are lines ending CR LF, replies are lines "<code>-<text>" followed by
//! a last "<code> <text>", and notifications (7xx) come the same way between replies.

/// SSIP's rate or pitch for AllAloud's: SSIP's run from -100 to 100 around the voice's own (0),
/// AllAloud's, as SAPI's, from -10 to 10. The ends and the middle meet; between them each AllAloud step
/// is ten of SSIP's. How fast a step sounds is each output module's own (espeak-ng's is not
/// SAPI's), to be measured against a SAPI voice before it is tuned.
pub fn ssip_scale(allaloud: i32) -> i32 {
    allaloud.clamp(-10, 10) * 10
}

/// SSIP's volume, -100 to 100, for AllAloud's, 0 to 100.
pub fn ssip_volume(allaloud: u16) -> i32 {
    i32::from(allaloud.min(100)) * 2 - 100
}

/// A message's text as SSML, which speech-dispatcher takes with `SSML_MODE on`: the text
/// escaped, a mark before it when it is one part of a reading, so the server says when the
/// part begins. AllAloud's markers around a role or a state (U+001D, U+001E), which SAPI and OneCore
/// leave out too, and the other control characters XML does not allow are left out.
pub fn ssml(text: &str, mark: Option<u64>) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    out.push_str("<speak>");
    if let Some(mark) = mark {
        out.push_str(&format!("<mark name=\"{mark}\"/>"));
    }
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push_str("</speak>");
    out
}

/// SPEAK's data: each line with CR LF, a line that starts with "." given another, and the end a
/// line holding "." alone.
pub fn speak_data(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for line in text.lines() {
        if line.starts_with('.') {
            out.push('.');
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str(".\r\n");
    out
}

/// One line the server sent: its code, whether more lines of the same reply follow, and its
/// text.
pub fn parse_line(line: &str) -> Option<(u16, bool, &str)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let code = line.get(..3)?.parse().ok()?;
    let more = match line.get(3..4) {
        Some("-") => true,
        Some(" ") | None => false,
        Some(_) => return None,
    };
    Some((code, more, line.get(4..).unwrap_or("")))
}

/// What a notification says of the messages being spoken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    Begin,
    End,
    Cancel,
    Pause,
    Resume,
    /// An index mark reached: the mark's name.
    Mark(String),
}

/// Maximum reply lines accepted from a single SSIP command reply to bound memory
/// against malformed or runaway servers while still accommodating real eSpeak NG
/// voice tables (~11,500 variant rows on Ubuntu 24.04).
pub const MAX_SSIP_REPLY_LINES: usize = 32_768;

/// Maximum length in bytes accepted for a single SSIP protocol line.
pub const MAX_SSIP_LINE_BYTES: usize = 8192;

/// Parsed SSIP 7xx event carrying message and client identity so stale
/// notifications from cancelled/superseded utterances are rejected cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SsipNotificationEvent {
    pub msg_id: Option<u64>,
    pub client_id: Option<u64>,
    pub kind: Notification,
}

/// One voice entry parsed from SSIP `LIST SYNTHESIS_VOICES`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SsipVoiceRow {
    pub name: String,
    pub language_raw: String,
    pub variant: String,
    pub normalized_bcp47: Option<String>,
}

/// The notification a reply of code 700 to 705 is; `lines` are its lines before the last (the
/// message id, the client id, and for a mark its name).
pub fn notification(code: u16, lines: &[String]) -> Option<Notification> {
    Some(match code {
        700 => Notification::Mark(lines.get(2)?.clone()),
        701 => Notification::Begin,
        702 => Notification::End,
        703 => Notification::Cancel,
        704 => Notification::Pause,
        705 => Notification::Resume,
        _ => return None,
    })
}

/// Parse an SSIP 7xx notification retaining its `msg_id` and `client_id`.
pub fn parse_notification_event(code: u16, lines: &[String]) -> Option<SsipNotificationEvent> {
    let kind = notification(code, lines)?;
    let msg_id = lines.first().and_then(|s| s.trim().parse::<u64>().ok());
    let client_id = lines.get(1).and_then(|s| s.trim().parse::<u64>().ok());
    Some(SsipNotificationEvent {
        msg_id,
        client_id,
        kind,
    })
}

/// Parse the queued message id from a `225 OK MESSAGE QUEUED` reply.
pub fn parse_queued_message_id(lines: &[String]) -> Option<u64> {
    if lines.len() < 2 {
        return None;
    }
    lines.first()?.trim().parse::<u64>().ok()
}

/// Normalize a Speech Dispatcher / eSpeak NG language tag (e.g. `en`, `en-us`,
/// `en-gb`, `en-029`, `he`, `he-il`, `iw`, `ru`, `ru-ru`, `en+f2`) into a
/// canonical BCP-47 tag suitable for `allaloud_core::settings::multilingual::Language::from_locale`.
pub fn normalize_ssip_locale(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    // Strip eSpeak NG voice variant suffixes like `+f2` / `+m1` and encoding suffixes.
    let base = trimmed
        .split(['+', '@', '.'])
        .next()
        .unwrap_or("")
        .replace('_', "-");
    let mut parts = base.split('-').filter(|p| !p.is_empty());
    let lang = parts.next()?.to_ascii_lowercase();
    let region_or_variant = parts.next();
    match lang.as_str() {
        "en" => {
            if let Some(sub) = region_or_variant {
                if sub.len() == 2 && sub.chars().all(|c| c.is_ascii_alphabetic()) {
                    return Some(format!("en-{}", sub.to_ascii_uppercase()));
                }
                if sub.len() == 3 && sub.chars().all(|c| c.is_ascii_digit()) {
                    return Some(format!("en-{sub}"));
                }
            }
            Some("en-US".to_owned())
        }
        "he" | "iw" => Some("he-IL".to_owned()),
        "ru" => Some("ru-RU".to_owned()),
        other
            if (2..=3).contains(&other.len()) && other.chars().all(|c| c.is_ascii_alphabetic()) =>
        {
            match region_or_variant {
                Some(sub) if sub.len() == 2 && sub.chars().all(|c| c.is_ascii_alphabetic()) => {
                    Some(format!("{other}-{}", sub.to_ascii_uppercase()))
                }
                _ => Some(other.to_owned()),
            }
        }
        _ => None,
    }
}

/// Parse `LIST SYNTHESIS_VOICES` reply lines (excluding the trailing `249 OK` line).
pub fn parse_voice_list(lines: &[String]) -> Vec<SsipVoiceRow> {
    let count = lines.len().saturating_sub(1);
    lines
        .iter()
        .take(count)
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next()?.trim();
            if name.is_empty() || name.chars().any(char::is_control) {
                return None;
            }
            let language_raw = parts.next().unwrap_or("").trim().to_owned();
            let variant = parts.next().unwrap_or("").trim().to_owned();
            let normalized_bcp47 = normalize_ssip_locale(&language_raw);
            Some(SsipVoiceRow {
                name: name.to_owned(),
                language_raw,
                variant,
                normalized_bcp47,
            })
        })
        .collect()
}

/// Parse `LIST OUTPUT_MODULES` reply lines (excluding the trailing `250 OK` line).
pub fn parse_output_modules(lines: &[String]) -> Vec<String> {
    let count = lines.len().saturating_sub(1);
    lines
        .iter()
        .take(count)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allalouds_scale_meets_ssips_at_the_ends_and_the_middle() {
        assert_eq!(ssip_scale(-10), -100);
        assert_eq!(ssip_scale(0), 0);
        assert_eq!(ssip_scale(10), 100);
        assert_eq!(ssip_scale(3), 30);
    }

    #[test]
    fn a_value_past_allalouds_scale_is_held_to_its_end() {
        assert_eq!(ssip_scale(25), 100);
        assert_eq!(ssip_scale(-11), -100);
    }

    #[test]
    fn the_volume_runs_from_ssips_bottom_to_its_top() {
        assert_eq!(ssip_volume(0), -100);
        assert_eq!(ssip_volume(50), 0);
        assert_eq!(ssip_volume(100), 100);
        assert_eq!(ssip_volume(150), 100);
    }

    #[test]
    fn ssml_escapes_the_text_and_marks_a_part() {
        assert_eq!(ssml("a < b & c", None), "<speak>a &lt; b &amp; c</speak>");
        assert_eq!(
            ssml("Hello", Some(7)),
            "<speak><mark name=\"7\"/>Hello</speak>"
        );
    }

    /// A focus's speech carries AllAloud's markers around its role and state ("Subscribe to
    /// updates ‹check box› ‹checked›"); XML allows neither, nor the other control characters.
    #[test]
    fn ssml_leaves_out_allalouds_markers_and_control_characters() {
        assert_eq!(
            ssml("OK \u{1d}Button\u{1e}\nTo activate\u{7}", None),
            "<speak>OK Button\nTo activate</speak>"
        );
    }

    #[test]
    fn speak_data_doubles_a_leading_dot_and_ends_with_one() {
        assert_eq!(speak_data("one\n.two"), "one\r\n..two\r\n.\r\n");
    }

    #[test]
    fn reply_lines_and_notifications() {
        assert_eq!(parse_line("225-21\r\n"), Some((225, true, "21")));
        assert_eq!(
            parse_line("225 OK MESSAGE QUEUED"),
            Some((225, false, "OK MESSAGE QUEUED"))
        );
        assert_eq!(parse_line("2x5 nonsense"), None);
        let lines = vec!["21".to_owned(), "3".to_owned(), "7".to_owned()];
        assert_eq!(
            notification(700, &lines),
            Some(Notification::Mark("7".to_owned()))
        );
        assert_eq!(notification(702, &lines), Some(Notification::End));
        assert_eq!(notification(225, &lines), None);
        assert_eq!(
            parse_notification_event(701, &lines),
            Some(SsipNotificationEvent {
                msg_id: Some(21),
                client_id: Some(3),
                kind: Notification::Begin,
            })
        );
        assert_eq!(
            parse_queued_message_id(&["42".into(), "OK MESSAGE QUEUED".into()]),
            Some(42)
        );
        assert_eq!(parse_queued_message_id(&["OK".into()]), None);
    }

    #[test]
    fn normalizes_espeak_and_ssip_locales_and_voice_lists() {
        assert_eq!(normalize_ssip_locale("en-us").as_deref(), Some("en-US"));
        assert_eq!(normalize_ssip_locale("en-gb").as_deref(), Some("en-GB"));
        assert_eq!(normalize_ssip_locale("en-029").as_deref(), Some("en-029"));
        assert_eq!(normalize_ssip_locale("en").as_deref(), Some("en-US"));
        assert_eq!(normalize_ssip_locale("en+f3").as_deref(), Some("en-US"));
        assert_eq!(normalize_ssip_locale("he").as_deref(), Some("he-IL"));
        assert_eq!(normalize_ssip_locale("iw").as_deref(), Some("he-IL"));
        assert_eq!(normalize_ssip_locale("ru").as_deref(), Some("ru-RU"));
        assert_eq!(normalize_ssip_locale("ru-ru").as_deref(), Some("ru-RU"));
        assert_eq!(normalize_ssip_locale("none"), None);
        assert_eq!(normalize_ssip_locale(""), None);

        let rows = parse_voice_list(&[
            "English (America)\ten-us\tnone".into(),
            "Hebrew\the\tnone".into(),
            "Russian\tru\tnone".into(),
            "OK VOICE LIST SENT".into(),
        ]);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.first().and_then(|r| r.normalized_bcp47.as_deref()),
            Some("en-US")
        );
        assert_eq!(
            rows.get(1).and_then(|r| r.normalized_bcp47.as_deref()),
            Some("he-IL")
        );
        assert_eq!(
            rows.get(2).and_then(|r| r.normalized_bcp47.as_deref()),
            Some("ru-RU")
        );

        let modules = parse_output_modules(&[
            "espeak-ng".into(),
            "dummy".into(),
            "OK OUTPUT MODULES LIST SENT".into(),
        ]);
        assert_eq!(modules, vec!["espeak-ng", "dummy"]);
    }
}
