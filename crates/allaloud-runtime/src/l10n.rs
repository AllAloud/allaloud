//! Localized EN/HE/RU runtime announcements, command reference strings, clock
//! formatting helpers, and web tool dialog labels.
//!
//! Neutral runtime module: zero OS APIs, zero platform `cfg`, zero panics.
//! Dynamic strings interpolated into Hebrew/Russian templates are wrapped in
//! Unicode First-Strong Isolate (`U+2068`) / Pop Directional Isolate (`U+2069`)
//! so mixed RTL/LTR titles and search queries never scramble punctuation.

use allaloud_core::clock::LocaleFormats;
use allaloud_core::settings::multilingual::{Language as ConfigLanguage, Provider};
use allaloud_core::settings::VoiceSettings;

/// First-Strong Isolate (`FSI`) + Pop Directional Isolate (`PDI`) for safe
/// mixed-script bidi interpolation in Hebrew and Russian templates.
const FSI: char = '\u{2068}';
const PDI: char = '\u{2069}';

/// Ordinary clipboard/edit shortcut intent observed as pass-through.
///
/// AllAloud NEVER reads OS clipboard contents; only the user's explicit
/// non-protected shortcut intent is confirmed via concise localized speech.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAction {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
}

/// Active UI and spoken feedback locale for runtime-generated messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiLocale {
    #[default]
    En,
    He,
    Ru,
}

/// Wrap direction reported when Virtual Find wraps across document boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindWrap {
    None,
    WrappedToTop,
    WrappedToBottom,
}

impl UiLocale {
    pub fn from_config_language(lang: ConfigLanguage) -> Self {
        match lang {
            ConfigLanguage::English => Self::En,
            ConfigLanguage::Hebrew => Self::He,
            ConfigLanguage::Russian => Self::Ru,
        }
    }

    /// Resolve runtime locale from canonical `VoiceSettings`. Defaults to
    /// English when multilingual settings are unset.
    pub fn from_voice_settings(settings: &VoiceSettings) -> Self {
        settings.multilingual.as_ref().map_or(Self::En, |ml| {
            Self::from_config_language(ml.default_language)
        })
    }

    /// Localized date/time formats matching this runtime locale.
    pub fn clock_formats(self) -> LocaleFormats {
        match self {
            Self::En => LocaleFormats::en_us(),
            Self::He => LocaleFormats::he_il(),
            Self::Ru => LocaleFormats::ru_ru(),
        }
    }

    fn isolate(self, text: &str) -> String {
        match self {
            Self::En => text.to_owned(),
            Self::He | Self::Ru => format!("{FSI}{text}{PDI}"),
        }
    }

    pub fn forms_mode(self) -> &'static str {
        match self {
            Self::En => "Forms mode",
            Self::He => "מצב טפסים",
            Self::Ru => "Режим форм",
        }
    }

    pub fn virtual_cursor(self) -> &'static str {
        match self {
            Self::En => "Virtual cursor",
            Self::He => "סמן וירטואלי",
            Self::Ru => "Виртуальный курсор",
        }
    }

    pub fn not_in_web_document(self) -> &'static str {
        match self {
            Self::En => "Not in a web document.",
            Self::He => "לא במסמך אינטרנט.",
            Self::Ru => "Не в веб-документе.",
        }
    }

    pub fn no_text_to_read(self) -> &'static str {
        match self {
            Self::En => "No text available to read continuously.",
            Self::He => "אין טקסט זמין לקריאה רציפה.",
            Self::Ru => "Нет текста для непрерывного чтения.",
        }
    }

    pub fn paused(self) -> &'static str {
        match self {
            Self::En => "AllAloud paused.",
            Self::He => "AllAloud מושהה.",
            Self::Ru => "AllAloud приостановлен.",
        }
    }

    pub fn resumed(self) -> &'static str {
        match self {
            Self::En => "AllAloud resumed.",
            Self::He => "AllAloud חודש.",
            Self::Ru => "AllAloud возобновлён.",
        }
    }

    pub fn clipboard_action(self, action: ClipboardAction) -> &'static str {
        match (self, action) {
            (Self::En, ClipboardAction::Copy) => "Copied",
            (Self::En, ClipboardAction::Cut) => "Cut",
            (Self::En, ClipboardAction::Paste) => "Pasted",
            (Self::En, ClipboardAction::SelectAll) => "Selected all",
            (Self::En, ClipboardAction::Undo) => "Undone",
            (Self::He, ClipboardAction::Copy) => "הועתק",
            (Self::He, ClipboardAction::Cut) => "נגזר",
            (Self::He, ClipboardAction::Paste) => "הודבק",
            (Self::He, ClipboardAction::SelectAll) => "הכל נבחר",
            (Self::He, ClipboardAction::Undo) => "בוטל",
            (Self::Ru, ClipboardAction::Copy) => "Скопировано",
            (Self::Ru, ClipboardAction::Cut) => "Вырезано",
            (Self::Ru, ClipboardAction::Paste) => "Вставлено",
            (Self::Ru, ClipboardAction::SelectAll) => "Выделено всё",
            (Self::Ru, ClipboardAction::Undo) => "Отменено",
        }
    }

    pub fn rate_at_max(self) -> &'static str {
        match self {
            Self::En => "Maximum speech rate.",
            Self::He => "מהירות דיבור מרבית.",
            Self::Ru => "Максимальная скорость речи.",
        }
    }

    pub fn rate_at_min(self) -> &'static str {
        match self {
            Self::En => "Minimum speech rate.",
            Self::He => "מהירות דיבור מזערית.",
            Self::Ru => "Минимальная скорость речи.",
        }
    }

    pub fn speech_rate_percent(self, percent: i32) -> String {
        match self {
            Self::En => format!("Speech rate {percent} percent."),
            Self::He => format!("מהירות דיבור {percent} אחוזים."),
            Self::Ru => {
                let n = usize::try_from(percent.max(0)).unwrap_or(0);
                let unit = ru_plural(n, "процент", "процента", "процентов");
                format!("Скорость речи {percent} {unit}.")
            }
        }
    }

    pub fn clock_unavailable(self) -> &'static str {
        match self {
            Self::En => "Local clock unavailable.",
            Self::He => "שעון מקומי אינו זמין.",
            Self::Ru => "Локальные часы недоступны.",
        }
    }

    pub fn table_coordinates_unavailable(self) -> &'static str {
        match self {
            Self::En => "Table coordinates unavailable.",
            Self::He => "קואורדינטות הטבלה אינן זמינות.",
            Self::Ru => "Координаты таблицы недоступны.",
        }
    }

    pub fn page_summary(
        self,
        title: Option<&str>,
        headings: usize,
        links: usize,
        landmarks: usize,
        controls: usize,
        tables: usize,
    ) -> String {
        match self {
            Self::En => {
                let header = match title {
                    Some(t) => format!("Page summary: {t}. "),
                    None => "Page summary: ".to_owned(),
                };
                format!(
                    "{header}{}, {}, {}, {}, {}.",
                    en_plural(headings, "heading", "headings"),
                    en_plural(links, "link", "links"),
                    en_plural(landmarks, "landmark", "landmarks"),
                    en_plural(controls, "form control", "form controls"),
                    en_plural(tables, "table", "tables"),
                )
            }
            Self::He => {
                let header = match title {
                    Some(t) => format!("סיכום עמוד: {}. ", self.isolate(t)),
                    None => "סיכום עמוד: ".to_owned(),
                };
                format!(
                    "{header}{}, {}, {}, {}, {}.",
                    he_plural(headings, "כותרת אחת", "כותרות"),
                    he_plural(links, "קישור אחד", "קישורים"),
                    he_plural(landmarks, "אזור אחד", "אזורים"),
                    he_plural(controls, "פקד טופס אחד", "פקדי טופס"),
                    he_plural(tables, "טבלה אחת", "טבלאות"),
                )
            }
            Self::Ru => {
                let header = match title {
                    Some(t) => format!("Сводка страницы: {}. ", self.isolate(t)),
                    None => "Сводка страницы: ".to_owned(),
                };
                format!(
                    "{header}{headings} {}, {links} {}, {landmarks} {}, {controls} {}, {tables} {}.",
                    ru_plural(headings, "заголовок", "заголовка", "заголовков"),
                    ru_plural(links, "ссылка", "ссылки", "ссылок"),
                    ru_plural(landmarks, "ориентир", "ориентира", "ориентиров"),
                    ru_plural(controls, "элемент формы", "элемента формы", "элементов формы"),
                    ru_plural(tables, "таблица", "таблицы", "таблиц"),
                )
            }
        }
    }

    // ---- Elements List labels and announcements ----

    pub fn elements_list_title(self) -> &'static str {
        match self {
            Self::En => "AllAloud Elements List",
            Self::He => "רשימת רכיבים של AllAloud",
            Self::Ru => "Список элементов AllAloud",
        }
    }

    pub fn elements_category_names(self) -> [&'static str; 6] {
        match self {
            Self::En => [
                "Headings",
                "Links",
                "Landmarks",
                "Form Controls",
                "Buttons",
                "Tables",
            ],
            Self::He => [
                "כותרות",
                "קישורים",
                "אזורים",
                "פקדי טופס",
                "כפתורים",
                "טבלאות",
            ],
            Self::Ru => [
                "Заголовки",
                "Ссылки",
                "Ориентиры",
                "Элементы форм",
                "Кнопки",
                "Таблицы",
            ],
        }
    }

    pub fn elements_label_category(self) -> &'static str {
        match self {
            Self::En => "Category",
            Self::He => "קטגוריה",
            Self::Ru => "Категория",
        }
    }

    pub fn elements_label_filter(self) -> &'static str {
        match self {
            Self::En => "Filter",
            Self::He => "סינון",
            Self::Ru => "Фильтр",
        }
    }

    pub fn elements_label_results(self) -> &'static str {
        match self {
            Self::En => "Elements",
            Self::He => "רכיבים",
            Self::Ru => "Элементы",
        }
    }

    pub fn elements_label_count(self) -> &'static str {
        match self {
            Self::En => "Matches",
            Self::He => "תוצאות",
            Self::Ru => "Совпадения",
        }
    }

    pub fn elements_label_jump(self) -> &'static str {
        match self {
            Self::En => "Jump",
            Self::He => "מעבר לרכיב",
            Self::Ru => "Перейти",
        }
    }

    pub fn elements_label_activate(self) -> &'static str {
        match self {
            Self::En => "Activate",
            Self::He => "הפעלה",
            Self::Ru => "Активировать",
        }
    }

    pub fn elements_label_close(self) -> &'static str {
        match self {
            Self::En => "Cancel",
            Self::He => "ביטול",
            Self::Ru => "Отмена",
        }
    }

    pub fn elements_count_summary(
        self,
        category_idx: usize,
        shown: usize,
        total: usize,
        filtered: bool,
    ) -> String {
        let cat = self
            .elements_category_names()
            .get(category_idx)
            .copied()
            .unwrap_or("Elements");
        match self {
            Self::En => {
                if shown == 0 {
                    if filtered {
                        format!("No matching {cat} (0 of {total}).")
                    } else {
                        format!("No {cat} in this document.")
                    }
                } else if filtered {
                    format!("{shown} of {total} {cat}.")
                } else if shown == 1 {
                    format!("1 item in {cat}.")
                } else {
                    format!("{shown} items in {cat}.")
                }
            }
            Self::He => {
                if shown == 0 {
                    if filtered {
                        format!("אין התאמות בקטגוריה {cat} (0 מתוך {total}).")
                    } else {
                        format!("אין פריטים בקטגוריה {cat}.")
                    }
                } else if filtered {
                    format!("{shown} מתוך {total} בקטגוריה {cat}.")
                } else {
                    format!("{shown} פריטים בקטגוריה {cat}.")
                }
            }
            Self::Ru => {
                if shown == 0 {
                    if filtered {
                        format!("Нет совпадений в категории {cat} (0 из {total}).")
                    } else {
                        format!("Нет элементов в категории {cat}.")
                    }
                } else if filtered {
                    format!("{shown} из {total} в категории {cat}.")
                } else {
                    let word = ru_plural(shown, "элемент", "элемента", "элементов");
                    format!("{shown} {word} в категории {cat}.")
                }
            }
        }
    }

    pub fn elements_jumped(self, label: &str) -> String {
        match self {
            Self::En => label.to_owned(),
            Self::He => format!("מעבר אל {}", self.isolate(label)),
            Self::Ru => format!("Переход: {}", self.isolate(label)),
        }
    }

    pub fn elements_activated(self, label: &str) -> String {
        match self {
            Self::En => format!("Activated {label}."),
            Self::He => format!("הופעל {}.", self.isolate(label)),
            Self::Ru => format!("Активировано: {}.", self.isolate(label)),
        }
    }

    pub fn elements_stale_refused(self) -> &'static str {
        match self {
            Self::En => "Element is no longer available in this document.",
            Self::He => "הרכיב אינו זמין עוד במסמך זה.",
            Self::Ru => "Элемент больше недоступен в этом документе.",
        }
    }

    pub fn elements_cancelled(self) -> &'static str {
        match self {
            Self::En => "Elements list closed.",
            Self::He => "רשימת הרכיבים נסגרה.",
            Self::Ru => "Список элементов закрыт.",
        }
    }

    // ---- Virtual Find in Page labels and announcements ----

    pub fn find_dialog_title(self) -> &'static str {
        match self {
            Self::En => "AllAloud Virtual Find",
            Self::He => "חיפוש וירטואלי של AllAloud",
            Self::Ru => "Виртуальный поиск AllAloud",
        }
    }

    pub fn find_label_query(self) -> &'static str {
        match self {
            Self::En => "Find text",
            Self::He => "טקסט לחיפוש",
            Self::Ru => "Найти текст",
        }
    }

    pub fn find_label_case_sensitive(self) -> &'static str {
        match self {
            Self::En => "Match case",
            Self::He => "התאמת רישיות",
            Self::Ru => "С учётом регистра",
        }
    }

    pub fn find_label_status(self) -> &'static str {
        match self {
            Self::En => "Matches",
            Self::He => "תוצאות",
            Self::Ru => "Совпадения",
        }
    }

    pub fn find_label_next(self) -> &'static str {
        match self {
            Self::En => "Find Next",
            Self::He => "חפש הבא",
            Self::Ru => "Найти далее",
        }
    }

    pub fn find_label_prev(self) -> &'static str {
        match self {
            Self::En => "Find Previous",
            Self::He => "חפש קודם",
            Self::Ru => "Найти ранее",
        }
    }

    pub fn find_label_cancel(self) -> &'static str {
        match self {
            Self::En => "Cancel",
            Self::He => "ביטול",
            Self::Ru => "Отмена",
        }
    }

    pub fn find_no_query(self) -> &'static str {
        match self {
            Self::En => "Enter text to find.",
            Self::He => "הזן טקסט לחיפוש.",
            Self::Ru => "Введите текст для поиска.",
        }
    }

    pub fn find_match_count_live(self, count: usize) -> String {
        match self {
            Self::En => {
                if count == 0 {
                    "No matches.".to_owned()
                } else {
                    format!("{}.", en_plural(count, "match", "matches"))
                }
            }
            Self::He => {
                if count == 0 {
                    "אין התאמות.".to_owned()
                } else {
                    format!("{}.", he_plural(count, "התאמה אחת", "התאמות"))
                }
            }
            Self::Ru => {
                if count == 0 {
                    "Совпадений не найдено.".to_owned()
                } else {
                    let word = ru_plural(count, "совпадение", "совпадения", "совпадений");
                    format!("{count} {word}.")
                }
            }
        }
    }

    pub fn find_no_match(self, _query: &str) -> String {
        match self {
            Self::En => "No matches found.".to_owned(),
            Self::He => "לא נמצאו התאמות.".to_owned(),
            Self::Ru => "Совпадений не найдено.".to_owned(),
        }
    }

    pub fn find_match_announcement(
        self,
        index_1based: usize,
        total: usize,
        wrap: FindWrap,
        line_context: &str,
    ) -> String {
        let context = self.isolate(line_context.trim());
        match self {
            Self::En => {
                let prefix = match wrap {
                    FindWrap::None => "",
                    FindWrap::WrappedToTop => "Wrapped to top. ",
                    FindWrap::WrappedToBottom => "Wrapped to bottom. ",
                };
                format!("{prefix}Match {index_1based} of {total}. {context}")
            }
            Self::He => {
                let prefix = match wrap {
                    FindWrap::None => "",
                    FindWrap::WrappedToTop => "גלישה לראש העמוד. ",
                    FindWrap::WrappedToBottom => "גלישה לתחתית העמוד. ",
                };
                format!("{prefix}התאמה {index_1based} מתוך {total}. {context}")
            }
            Self::Ru => {
                let prefix = match wrap {
                    FindWrap::None => "",
                    FindWrap::WrappedToTop => "Переход к началу страницы. ",
                    FindWrap::WrappedToBottom => "Переход к концу страницы. ",
                };
                format!("{prefix}Совпадение {index_1based} из {total}. {context}")
            }
        }
    }

    pub fn find_cancelled(self) -> &'static str {
        match self {
            Self::En => "Virtual find closed.",
            Self::He => "החיפוש הווירטואלי נסגר.",
            Self::Ru => "Виртуальный поиск закрыт.",
        }
    }

    pub fn find_document_changed(self) -> &'static str {
        match self {
            Self::En => "Document changed; virtual find closed.",
            Self::He => "המסמך השתנה; החיפוש הווירטואלי נסגר.",
            Self::Ru => "Документ изменился; виртуальный поиск закрыт.",
        }
    }

    /// Concise, platform-accurate Command Reference text for Control Center.
    pub fn command_reference(self, provider: Provider) -> String {
        match (self, provider) {
            (Self::En, Provider::MacAvSpeech) => {
                "macOS Commands: Control stops speech & Say All. Ctrl+Shift+Cmd + M Pause/Resume, T Title, Tab Focus, B Window, I Line, K Word, Comma Char, P Paragraph, S Selection, A Say All, ]/[ Faster/Slower rate, D Time/Date (2x), G Page Summary, E Elements List, F Virtual Find, J/U Find Next/Prev. Object Review: Ctrl+Shift+Cmd + Up Parent, Down Child, Left/Right Siblings, N/V Next/Prev Object, O Current, Return Activate, Delete Sync Focus. Web (Chrome/WKWebView): H/1-6 Headings, U/V Links, R/Q Landmarks, F/E/B/X/C Forms, T Tables (Ctrl+Opt+Arrows Cells, Ctrl+Opt+Shift+Arrows Edges, Ctrl+Opt+Home/End First/Last, Ctrl+Opt+C Current Cell), L/I Lists, Enter/Space Activate or Forms mode, Esc Browse mode, Ctrl+Shift+Cmd+Z Toggle mode, Ctrl+Shift+Cmd+Esc Emergency Stop. Browser Cmd+F and clipboard shortcuts pass through."
                    .into()
            }
            (Self::En, Provider::WindowsOneCore | Provider::WindowsSapi5) => {
                "Windows Commands (SR = Insert or CapsLock): Control stops speech & Say All. SR + Shift+P Pause/Resume, T Title, Tab Focus, B Window, Up Line, Down Say All, Shift+Down Selection, Numpad5 Word, F12 Time/Date (2x), Ctrl+I Page Summary, F7 Elements List (F6 Headings, F5 Form Controls), Ctrl+F Virtual Find, F3/Shift+F3 Find Next/Prev, Ctrl+Alt+PageUp/PageDown Faster/Slower rate. Object Review: SR+Alt + Up Parent, Down Child, Left/Right Siblings, N/P Next/Prev Object, Space Current, Enter Activate, Backspace Sync Focus. Web (Edge): H/1-6 Headings, U/V Links, R/Q Landmarks, F/E/B/X/C Forms, T Tables (Ctrl+Alt+Arrows Cells, Ctrl+Alt+Shift+Arrows Edges, Ctrl+Alt+Home/End First/Last, Ctrl+Alt+Numpad5 Current Cell), L/I Lists, Enter/Space Activate or Forms mode, Esc Browse mode, SR+Z Toggle mode, Ctrl+Alt+Shift+Esc Emergency Stop. Browser Ctrl+F and clipboard shortcuts pass through."
                    .into()
            }
            (Self::En, Provider::LinuxSpeechDispatcher) => {
                "Linux X11 Commands (SR = Insert, verified window only): Control stops speech. SR + Down Say All; Left/Right skip, Shift+P pauses/resumes Say All. SR + T Title, Tab Focus, Up Line, Shift+Down Selection, F12 Time/Date, Ctrl+I Page Summary, F7 Links, F6 Headings, F5 Forms, Ctrl+F Virtual Find, F3/Shift+F3 Find Next/Prev. Browse H/U/R/T/F; Ctrl+Alt+Arrows within tables, Ctrl+Alt+PageUp/PageDown change rate. Browser Ctrl+F and clipboard shortcuts pass through. Stop or Emergency Stop in Control Center restores ordinary input."
                    .into()
            }
            (Self::He, Provider::MacAvSpeech) => {
                "פקודות macOS: מקש Control עוצר דיבור וקריאה רציפה. Ctrl+Shift+Cmd + T כותרת, Tab מוקד, I שורה, K מילה, S בחירה, A קריאה רציפה, ]/[ מהירות, D שעה/תאריך, G סיכום עמוד, E רשימת רכיבים, F חיפוש וירטואלי, J/U הבא/קודם, Z החלפת מצב טפסים/עיון, Esc עצירת חירום. טבלאות: T מעבר לטבלה, Ctrl+Option+חצים מעבר תאים."
                    .into()
            }
            (Self::He, Provider::WindowsOneCore | Provider::WindowsSapi5) => {
                "פקודות Windows (SR = Insert או CapsLock): Control עוצר דיבור. SR + T כותרת, Tab מוקד, Up שורה, Down קריאה רציפה, Shift+Down בחירה, F12 שעה/תאריך, Ctrl+I סיכום עמוד, F7 רשימת רכיבים, Ctrl+F חיפוש וירטואלי, F3/Shift+F3 הבא/קודם, Ctrl+Alt+PageUp/PageDown מהירות, SR+Z החלפת מצב, Ctrl+Alt+Shift+Esc עצירת חירום. טבלאות: T מעבר לטבלה, Ctrl+Alt+חצים מעבר תאים."
                    .into()
            }
            (Self::He, Provider::LinuxSpeechDispatcher) => {
                "פקודות Linux X11 (SR = Insert, חלון מאומת בלבד): Control עוצר דיבור. SR + Down קריאה רציפה; חצים שמאלה/ימינה דילוג, SR + Shift+P השהיה/המשך הקריאה. SR + T כותרת, Tab מוקד, Up שורה, Shift+Down בחירה, F12 שעה/תאריך, Ctrl+I סיכום עמוד, F7 קישורים, F6 כותרות, F5 טפסים, Ctrl+F חיפוש וירטואלי, F3/Shift+F3 הבא/קודם. גלישה H/U/R/T/F, Ctrl+Alt+חצים בתוך טבלה, Ctrl+Alt+PageUp/PageDown מהירות. עצירה או עצירת חירום במרכז הבקרה משחררות מקלדת."
                    .into()
            }
            (Self::Ru, Provider::MacAvSpeech) => {
                "Команды macOS: Control останавливает речь и непрерывное чтение. Ctrl+Shift+Cmd + T заголовок, Tab фокус, I строка, K слово, S выделение, A читать всё, ]/[ скорость, D время/дата, G сводка страницы, E список элементов, F виртуальный поиск, J/U далее/ранее, Z режим форм/обзора, Esc аварийная остановка. Таблицы: T к таблице, Ctrl+Option+стрелки по ячейкам."
                    .into()
            }
            (Self::Ru, Provider::WindowsOneCore | Provider::WindowsSapi5) => {
                "Команды Windows (SR = Insert или CapsLock): Control останавливает речь. SR + T заголовок, Tab фокус, Up строка, Down читать всё, Shift+Down выделение, F12 время/дата, Ctrl+I сводка страницы, F7 список элементов, Ctrl+F виртуальный поиск, F3/Shift+F3 далее/ранее, Ctrl+Alt+PageUp/PageDown скорость, SR+Z режим, Ctrl+Alt+Shift+Esc аварийная остановка. Таблицы: T к таблице, Ctrl+Alt+стрелки по ячейкам."
                    .into()
            }
            (Self::Ru, Provider::LinuxSpeechDispatcher) => {
                "Команды Linux X11 (SR = Insert, только проверенное окно): Control останавливает речь. SR + Down читать всё; Влево/Вправо пропуск строки, SR + Shift+P пауза/продолжение чтения. SR + T заголовок, Tab фокус, Up строка, Shift+Down выделение, F12 время/дата, Ctrl+I сводка страницы, F7 ссылки, F6 заголовки, F5 формы, Ctrl+F виртуальный поиск, F3/Shift+F3 далее/ранее. Навигация H/U/R/T/F, Ctrl+Alt+стрелки внутри таблиц, Ctrl+Alt+PageUp/PageDown скорость. Стоп или аварийный стоп в Центре управления освобождает клавиатуру."
                    .into()
            }
        }
    }
}

fn en_plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

fn he_plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_owned()
    } else {
        format!("{n} {many}")
    }
}

fn ru_plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let mod100 = n % 100;
    let mod10 = n % 10;
    if mod10 == 1 && mod100 != 11 {
        one
    } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        few
    } else {
        many
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn en_he_ru_parameter_expansion_and_bidi_isolation() {
        let en = UiLocale::En.page_summary(Some("Portal Home"), 1, 2, 1, 3, 1);
        assert!(en.contains("Portal Home"), "{en}");
        assert!(en.contains("1 heading"), "{en}");
        assert!(en.contains("2 links"), "{en}");
        assert!(en.contains("3 form controls"), "{en}");

        let he = UiLocale::He.page_summary(Some("Portal Home"), 1, 2, 1, 3, 1);
        assert!(he.contains("סיכום עמוד"), "{he}");
        assert!(he.contains("\u{2068}Portal Home\u{2069}"), "{he}");
        assert!(he.contains("כותרת אחת"), "{he}");
        assert!(he.contains("2 קישורים"), "{he}");

        let ru = UiLocale::Ru.page_summary(Some("Portal Home"), 1, 2, 5, 21, 3);
        assert!(ru.contains("Сводка страницы"), "{ru}");
        assert!(ru.contains("1 заголовок"), "{ru}");
        assert!(ru.contains("2 ссылки"), "{ru}");
        assert!(ru.contains("5 ориентиров"), "{ru}");
        assert!(ru.contains("21 элемент формы"), "{ru}");
        assert!(ru.contains("3 таблицы"), "{ru}");

        assert_eq!(UiLocale::En.clock_unavailable(), "Local clock unavailable.");
        assert_eq!(UiLocale::He.clock_unavailable(), "שעון מקומי אינו זמין.");
        assert_eq!(
            UiLocale::Ru.clock_unavailable(),
            "Локальные часы недоступны."
        );

        let he_find =
            UiLocale::He.find_match_announcement(1, 3, FindWrap::WrappedToTop, "שלום World 2026");
        assert!(he_find.contains("גלישה לראש העמוד"), "{he_find}");
        assert!(
            he_find.contains("\u{2068}שלום World 2026\u{2069}"),
            "{he_find}"
        );

        assert_eq!(
            UiLocale::Ru.speech_rate_percent(55),
            "Скорость речи 55 процентов."
        );
        assert_eq!(
            UiLocale::Ru.speech_rate_percent(51),
            "Скорость речи 51 процент."
        );
    }
}
