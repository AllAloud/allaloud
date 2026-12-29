//! Persisted language voice choices, separate from native catalog evidence.
//! A configured voice is a request, not proof of presence or offline speech.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Off,
    MetadataOnly,
    Auto,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Hebrew,
    Russian,
}

impl Language {
    /// Conservative locale interpretation: no guessing from voice names;
    /// reject contradictory explicit script tags. Native LCIDs are normalized
    /// by their provider adapter before reaching this interface.
    pub fn from_locale(tag: &str) -> Option<Self> {
        let id: unic_langid::LanguageIdentifier = tag.parse().ok()?;
        let (lang, script) = match id.language.as_str() {
            "en" => (Self::English, "Latn"),
            "he" | "iw" => (Self::Hebrew, "Hebr"),
            "ru" => (Self::Russian, "Cyrl"),
            _ => return None,
        };
        if id.script.is_some_and(|s| s.as_str() != script) {
            return None;
        }
        Some(lang)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    MacAvSpeech,
    WindowsSapi5,
    WindowsOneCore,
    LinuxSpeechDispatcher,
}

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Self::MacAvSpeech => "macos-avspeech",
            Self::WindowsSapi5 => "windows-sapi5",
            Self::WindowsOneCore => "windows-onecore",
            Self::LinuxSpeechDispatcher => "linux-speech-dispatcher",
        }
    }
}

/// Opaque provider ID, never an ambiguous display name. Rate is the existing
/// logical -10..10 scale; the provider must verify the actual native mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceChoice {
    pub provider: Provider,
    pub id: String,
    pub rate: i16,
}
impl VoiceChoice {
    pub fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 1024
            && !self.id.chars().any(char::is_control)
            && (-10..=10).contains(&self.rate)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LanguageVoices {
    pub english: Option<VoiceChoice>,
    pub hebrew: Option<VoiceChoice>,
    pub russian: Option<VoiceChoice>,
}

impl LanguageVoices {
    pub fn choice(&self, language: Language) -> Option<&VoiceChoice> {
        match language {
            Language::English => self.english.as_ref(),
            Language::Hebrew => self.hebrew.as_ref(),
            Language::Russian => self.russian.as_ref(),
        }
    }
}

/// Stored inside the existing VoiceSettings and named voice profiles.
/// None in VoiceSettings means the legacy Off behavior. Explicit Off retains
/// selected voices without enabling automatic speech or inspecting a catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MultilingualSettings {
    pub mode: Mode,
    pub default_language: Language,
    /// Optional, explicit fallback. None refuses unavailable language runs.
    pub fallback_language: Option<Language>,
    pub voices: LanguageVoices,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locales_are_conservative_and_legacy_hebrew_is_recognized() {
        for (tag, expected) in [
            ("en-US", Some(Language::English)),
            ("EN-gb", Some(Language::English)),
            ("he-IL", Some(Language::Hebrew)),
            ("iw-IL", Some(Language::Hebrew)),
            ("ru-Cyrl-RU", Some(Language::Russian)),
            ("ru-Latn", None),
            ("he-Latn", None),
            ("en-Cyrl", None),
            ("fr-FR", None),
            ("und", None),
            ("", None),
            ("ru--RU", None),
        ] {
            assert_eq!(Language::from_locale(tag), expected, "{tag}");
        }
    }
}
