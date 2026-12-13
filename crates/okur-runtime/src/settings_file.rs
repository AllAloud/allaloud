//! Okur's settings files, in TOML, by layer ([`okur_core::settings_layers`]), each holding only
//! what it changes from the layers below it:
//! - `settings.toml`: for all applications;
//! - `applications/<application>.toml`: one application's, named as
//!   [`okur_core::settings_layers::application_id`] names it (`notepad.toml`);
//! - `sites/<host>.toml`: one web site's (`mail.example.org.toml`), which can be copied to
//!   another user, as JAWS's Personalized Web Settings can.
//!
//! The session's layer is never written. Okur writes only the values that changed, so the
//! comments and order a user gives a file stay.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use okur_core::settings::{SettingsLoadReport, SettingsSaveReport, SettingsStore};
use okur_core::settings_layers::{SettingsLayers, Values};
use serde_json::Value;

const GLOBAL: &str = "settings.toml";
const APPLICATIONS: &str = "applications";
const SITES: &str = "sites";

/// The folder of Okur's settings files.
#[derive(Debug, Clone)]
pub struct SettingsFolder {
    folder: PathBuf,
    /// What each settings file held when it was last read or written, by path: a save writes
    /// only the files whose values changed. It read every application's and site's file to
    /// list them, then read and rewrote each one, on the engine's thread: 100 ms with 300 site
    /// files (performance review 2026-10-25, finding 7).
    known: Arc<Mutex<HashMap<PathBuf, Values>>>,
    load_report: Arc<Mutex<Option<SettingsLoadReport>>>,
    save_report: Arc<Mutex<Option<SettingsSaveReport>>>,
}

impl SettingsFolder {
    /// The settings files in `folder` (the program says where).
    pub fn at(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
            known: Arc::default(),
            load_report: Arc::default(),
            save_report: Arc::default(),
        }
    }

    /// Notes that the file at `path` holds `values`.
    fn know(&self, path: &Path, values: &Values) {
        if let Ok(mut known) = self.known.lock() {
            known.insert(path.to_owned(), values.clone());
        }
    }

    /// Whether the file at `path` is known to hold `values` already.
    fn holds(&self, path: &Path, values: &Values) -> bool {
        self.known
            .lock()
            .is_ok_and(|known| known.get(path) == Some(values))
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Read-only pre-admission report; leaves the report available for the
    /// normal accessible runtime recovery notice.
    pub fn startup_load_report(&self) -> Option<SettingsLoadReport> {
        self.load_report.lock().ok().and_then(|report| *report)
    }

    /// The saved layers. A missing file is an empty layer; a file that cannot be read is
    /// logged and left out.
    pub fn load(&self) -> SettingsLayers {
        let mut report = SettingsLoadReport::default();
        let mut layers = SettingsLayers {
            global: read_values(&self.folder.join(GLOBAL), &mut report).unwrap_or_default(),
            ..SettingsLayers::default()
        };
        self.know(&self.folder.join(GLOBAL), &layers.global);
        for (kind, layer) in [
            (APPLICATIONS, &mut layers.applications),
            (SITES, &mut layers.sites),
        ] {
            let folder = self.folder.join(kind);
            for (name, values) in read_folder(&folder, &mut report) {
                self.know(&folder.join(format!("{name}.toml")), &values);
                layer.insert(name, values);
            }
        }
        if let Ok(mut result) = self.load_report.lock() {
            *result = (report != SettingsLoadReport::default()).then_some(report);
        }
        layers
    }

    /// Writes `values` into the file at `path`, changing only what differs, through a
    /// temporary file so that a failure never leaves half a file.
    fn write(path: &Path, values: &Values, heading: &str) -> Result<LayerWrite, LayerFailure> {
        Self::write_with_preservation(path, values, heading, preserve_unreadable_layer)
    }

    fn write_with_preservation(
        path: &Path,
        values: &Values,
        heading: &str,
        preserve: impl FnOnce(&Path, &[u8]) -> std::io::Result<()>,
    ) -> Result<LayerWrite, LayerFailure> {
        let existing = match std::fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if existing.is_none() && values.is_empty() {
            return Ok(LayerWrite::Unchanged);
        }
        let existing_text = existing
            .as_deref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok());
        let mut recovering = false;
        let mut document = if existing.is_some() {
            match existing_text.and_then(|text| text.parse::<toml_edit::DocumentMut>().ok()) {
                Some(document) => document,
                None => {
                    // Never replace an unreadable original unless we have a
                    // validated recovery copy. The original bytes are kept
                    // before any replacement, only on an explicit save.
                    let (text, _) = read_last_good(path).ok_or_else(|| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "settings recovery unavailable",
                        )
                    })?;
                    recovering = true;
                    text.parse::<toml_edit::DocumentMut>()
                        .map_err(std::io::Error::other)?
                }
            }
        } else {
            let mut document = toml_edit::DocumentMut::new();
            document.decor_mut().set_prefix(heading);
            document
        };
        sync(document.as_table_mut(), values);
        let text = document.to_string();
        let readable =
            parse_values(&text).is_some_and(|layer| SettingsLayers::layer_is_readable(&layer));
        if recovering && !readable {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid settings recovery",
            )
            .into());
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if let Some(bytes) = existing.as_deref().filter(|_| recovering) {
            preserve(path, bytes).map_err(|_| LayerFailure::Preservation)?;
        }
        if existing_text != Some(text.as_str()) {
            write_layer_snapshot(path, &text)?;
        }
        // A partially readable hand-edited layer may still have useful
        // siblings, but must never replace the last wholly readable copy.
        if readable {
            let backup = last_good_path(path);
            if std::fs::read_to_string(&backup).ok().as_deref() != Some(text.as_str())
                && write_layer_snapshot(&backup, &text).is_err()
            {
                return Ok(LayerWrite::BackupFailed);
            }
        } else {
            return Ok(LayerWrite::BackupFailed);
        }
        Ok(LayerWrite::Saved)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerWrite {
    Unchanged,
    Saved,
    BackupFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerFailure {
    Primary,
    Preservation,
}

impl From<std::io::Error> for LayerFailure {
    fn from(_: std::io::Error) -> Self {
        Self::Primary
    }
}

/// Recovery sidecars are not .toml layers and are never enumerated as profiles.
fn last_good_path(path: &Path) -> PathBuf {
    path.with_extension("toml.last-good")
}

fn read_last_good(path: &Path) -> Option<(String, Values)> {
    let text = std::fs::read_to_string(last_good_path(path)).ok()?;
    let values = parse_values(&text)?;
    SettingsLayers::layer_is_readable(&values).then_some((text, values))
}

/// The already-pinned portable tempfile implementation creates a private
/// exclusive sibling (owner-only on Unix). Windows inherits directory ACLs.
/// No platform-specific code or alternate configuration root is introduced.
fn private_layer_file(path: &Path) -> std::io::Result<tempfile::NamedTempFile> {
    let mut prefix = path
        .file_name()
        .ok_or(std::io::ErrorKind::InvalidInput)?
        .to_os_string();
    prefix.push(".tmp-");
    let folder = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    tempfile::Builder::new().prefix(&prefix).tempfile_in(folder)
}

fn preserve_unreadable_layer(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    preserve_original_with(path, |file| file.write_all(bytes))
}

fn preserve_original_with(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut temporary = private_layer_file(path)?;
    write(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    // No .unreadable receipt is published until the complete bytes are
    // synced. A failed write drops only its own private temporary file.
    let mut name = path
        .file_name()
        .ok_or(std::io::ErrorKind::InvalidInput)?
        .to_os_string();
    name.push(".unreadable-");
    name.push(
        temporary
            .path()
            .file_name()
            .ok_or(std::io::ErrorKind::InvalidInput)?,
    );
    temporary
        .persist_noclobber(path.with_file_name(name))
        .map_err(|error| error.error)?;
    Ok(())
}

fn write_layer_snapshot(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut temporary = private_layer_file(path)?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Writes `text` as the file at `path` through a temporary file, on the disk before it takes
/// the file's name: renamed with its data still in the cache, a power cut could leave the new
/// name on a file that does not parse, which the next save then replaced (performance review
/// 2026-11-02, speech finding 7).
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let temporary = path.with_extension("toml.tmp");
    {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    std::fs::rename(&temporary, path)
}

/// Moves a file that does not parse aside, beside it with `.unreadable` and the time in its
/// name, so that the next save does not write over what it holds: one hand-edit's typo, then
/// one PlaceMarker added, and every PlaceMarker saved was gone. The name is returned.
fn set_aside(path: &Path) -> Option<PathBuf> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let mut name = path.file_name()?.to_os_string();
    name.push(format!(".unreadable-{seconds}"));
    let aside = path.with_file_name(name);
    std::fs::rename(path, &aside).ok()?;
    Some(aside)
}

impl SettingsFolder {
    fn save_layers(&self, layers: &SettingsLayers) -> SettingsSaveReport {
        let mut report = SettingsSaveReport::default();
        let mut directory_failures = 0;
        // A file is written only when its values changed, and is then known to hold them.
        let mut save = |path: PathBuf, values: &Values, heading: &str| {
            if self.holds(&path, values) {
                return;
            }
            match Self::write(&path, values, heading) {
                Ok(LayerWrite::Unchanged) => self.know(&path, values),
                Ok(LayerWrite::Saved) => {
                    self.know(&path, values);
                    report.saved += 1;
                }
                Ok(LayerWrite::BackupFailed) => {
                    // Primary may now differ from the old cache. Forget it
                    // so a subsequent revert cannot skip the actual write.
                    if let Ok(mut known) = self.known.lock() {
                        known.remove(&path);
                    }
                    report.saved += 1;
                    report.recovery_copy_failed += 1;
                }
                Err(LayerFailure::Primary) => report.failed += 1,
                Err(LayerFailure::Preservation) => {
                    report.failed += 1;
                    report.original_preservation_failed += 1;
                }
            }
        };
        save(
            self.folder.join(GLOBAL),
            &layers.global,
            "# Okur's settings for all applications: only what differs from Okur's defaults.\n\
             # Okur rewrites only the values it changes; comments stay.\n",
        );
        for (kind, layer, heading) in [
            (
                APPLICATIONS,
                &layers.applications,
                "# Okur's settings for one application: only what differs from settings.toml.\n",
            ),
            (
                SITES,
                &layers.sites,
                "# Okur's settings for one web site: only what differs from its application's.\n",
            ),
        ] {
            let folder = self.folder.join(kind);
            // A layer that was emptied loses its values; the file and its comments stay.
            match file_names(&folder) {
                Ok(names) => {
                    for name in names {
                        if !layer.contains_key(&name) {
                            save(folder.join(format!("{name}.toml")), &Values::new(), heading);
                        }
                    }
                }
                Err(_) => directory_failures += 1,
            }
            for (name, values) in layer {
                save(folder.join(format!("{name}.toml")), values, heading);
            }
        }
        report.failed += directory_failures;
        if report.failed != 0 || report.recovery_copy_failed != 0 {
            tracing::warn!(?report, "settings snapshot not fully saved");
        }
        report
    }
}

impl SettingsStore for SettingsFolder {
    fn save(&self, layers: &SettingsLayers) {
        let report = self.save_layers(layers);
        if let Ok(mut result) = self.save_report.lock() {
            *result = Some(report);
        }
    }

    fn take_save_report(&self) -> Option<SettingsSaveReport> {
        self.save_report.try_lock().ok()?.take()
    }

    fn take_load_report(&self) -> Option<SettingsLoadReport> {
        self.load_report.try_lock().ok()?.take()
    }

    fn save_history(&self, history: &okur_core::ui::settings_tree::SavedHistory) {
        self.save_own(
            LAST_CHANGED,
            "Okur's Last Changed Settings: each change's place and setting, newest first.",
            history,
        );
    }
}

/// The settings folder written on a thread of its own: Apply and OK hand it what to keep and go
/// on, and the files are written behind them, the newest of what waits only. They were written
/// on the engine's thread, which the keyboard hook waits on: 100 ms with 300 site files
/// (performance review 2026-10-25, finding 7).
#[derive(Clone)]
pub struct BackgroundStore {
    wake: std::sync::mpsc::SyncSender<()>,
    pending: Arc<(Mutex<PendingWrites>, std::sync::Condvar)>,
    folder: SettingsFolder,
    started: bool,
}

/// All operations carry complete snapshots, so only the latest pending value
/// of each file is necessary. A generation barrier replaces queued flushes.
enum Write {
    Layers(SettingsLayers),
    History(okur_core::ui::settings_tree::SavedHistory),
    Own(&'static str, OwnWrite),
}

type OwnWrite = Box<dyn FnOnce(&SettingsFolder) + Send>;

#[derive(Default)]
struct PendingWrites {
    layers: Option<SettingsLayers>,
    history: Option<okur_core::ui::settings_tree::SavedHistory>,
    own: HashMap<&'static str, OwnWrite>,
    submitted: u64,
    completed: u64,
    layer_generation: u64,
    layer_report: Option<SettingsSaveReport>,
}

impl PendingWrites {
    fn complete_layers(&mut self, generation: u64, report: SettingsSaveReport) {
        if self.layer_generation == generation {
            self.layer_report = Some(report);
        }
    }
}

const FLUSH_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

impl BackgroundStore {
    pub fn new(folder: SettingsFolder) -> Self {
        let (wake, waiting) = std::sync::mpsc::sync_channel::<()>(1);
        let pending = Arc::new((
            Mutex::new(PendingWrites::default()),
            std::sync::Condvar::new(),
        ));
        let writer = folder.clone();
        let work = Arc::clone(&pending);
        let started = std::thread::Builder::new()
            .name("okur-settings".into())
            .spawn(move || {
                while waiting.recv().is_ok() {
                    let (layers, history, own, generation, layer_generation) = {
                        let Ok(mut state) = work.0.lock() else {
                            break;
                        };
                        (
                            state.layers.take(),
                            state.history.take(),
                            std::mem::take(&mut state.own),
                            state.submitted,
                            state.layer_generation,
                        )
                    };
                    let layer_report = layers.map(|layers| writer.save_layers(&layers));
                    if let Some(history) = history {
                        writer.save_history(&history);
                    }
                    for (_, job) in own {
                        job(&writer);
                    }
                    if let Ok(mut state) = work.0.lock() {
                        if let Some(report) = layer_report {
                            state.complete_layers(layer_generation, report);
                        }
                        state.completed = generation;
                        work.1.notify_all();
                    }
                }
            });
        let started = match started {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!(error = %e, "settings writer not started: settings written at once");
                false
            }
        };
        Self {
            wake,
            pending,
            folder,
            started,
        }
    }

    fn submit(&self, write: Write) {
        if !self.started {
            match write {
                Write::Layers(layers) => self.folder.save(&layers),
                Write::History(history) => self.folder.save_history(&history),
                Write::Own(_, job) => job(&self.folder),
            }
            return;
        }
        {
            let Ok(mut state) = self.pending.0.lock() else {
                tracing::error!("settings mailbox poisoned");
                return;
            };
            state.submitted = state.submitted.saturating_add(1);
            match write {
                Write::Layers(layers) => {
                    state.layer_generation = state.submitted;
                    state.layer_report = None;
                    state.layers = Some(layers);
                }
                Write::History(history) => state.history = Some(history),
                Write::Own(name, job) => {
                    state.own.insert(name, job);
                }
            }
        }
        // Full means the writer has already been notified. No disk I/O or
        // waiting for capacity on the engine thread.
        if matches!(
            self.wake.try_send(()),
            Err(std::sync::mpsc::TrySendError::Disconnected(_))
        ) {
            tracing::error!("settings writer stopped; latest snapshots not persisted");
            if let Ok(mut state) = self.pending.0.lock() {
                let failed = state.layers.take().map(|_| SettingsSaveReport {
                    failed: 1,
                    ..SettingsSaveReport::default()
                });
                state.layer_report = failed.or(state.layer_report);
            }
        }
    }

    /// Waits for the generation submitted at entry. As before, this reports
    /// writer completion, not the success of every underlying filesystem write.
    pub fn flush_within(&self, wait: std::time::Duration) -> bool {
        if !self.started {
            return true;
        }
        let Ok(state) = self.pending.0.lock() else {
            return false;
        };
        let generation = state.submitted;
        self.pending
            .1
            .wait_timeout_while(state, wait, |state| state.completed < generation)
            .is_ok_and(|(state, _)| state.completed >= generation)
    }

    fn own<T: Send + 'static>(&self, name: &'static str, value: T, write: fn(&SettingsFolder, &T)) {
        let job: OwnWrite = Box::new(move |folder| write(folder, &value));
        self.submit(Write::Own(name, job));
    }
}

impl okur_core::labels::LabelStore for BackgroundStore {
    fn save(&self, labels: &okur_core::labels::CustomLabels) {
        self.own(LABELS, labels.clone(), |folder, labels| {
            okur_core::labels::LabelStore::save(folder, labels)
        });
    }
}

impl okur_core::spreadsheet::TitleStore for BackgroundStore {
    fn save(&self, titles: &okur_core::spreadsheet::WorkbookTitles) {
        self.own(EXCEL_TITLES, titles.clone(), |folder, titles| {
            okur_core::spreadsheet::TitleStore::save(folder, titles)
        });
    }
}

impl okur_core::placemarkers::PlaceMarkerStore for BackgroundStore {
    fn save(&self, markers: &okur_core::placemarkers::PlaceMarkers) {
        self.own(PLACEMARKERS, markers.clone(), |folder, markers| {
            okur_core::placemarkers::PlaceMarkerStore::save(folder, markers)
        });
    }
}

impl okur_core::flexible_web::RuleStore for BackgroundStore {
    fn save(&self, rules: &okur_core::flexible_web::Rules) {
        self.own(FLEXIBLE_WEB, rules.clone(), |folder, rules| {
            okur_core::flexible_web::RuleStore::save(folder, rules)
        });
    }
}

impl okur_core::ui::notifications::NotificationRuleStore for BackgroundStore {
    fn save(&self, rules: &okur_core::ui::notifications::NotificationRules) {
        self.own(NOTIFICATION_RULES, rules.clone(), |folder, rules| {
            okur_core::ui::notifications::NotificationRuleStore::save(folder, rules)
        });
    }
}

impl SettingsStore for BackgroundStore {
    fn save(&self, layers: &SettingsLayers) {
        self.submit(Write::Layers(layers.clone()));
    }

    fn take_save_report(&self) -> Option<SettingsSaveReport> {
        if !self.started {
            return self.folder.take_save_report();
        }
        self.pending.0.try_lock().ok()?.layer_report.take()
    }

    fn take_load_report(&self) -> Option<SettingsLoadReport> {
        self.folder.take_load_report()
    }

    fn save_history(&self, history: &okur_core::ui::settings_tree::SavedHistory) {
        self.submit(Write::History(history.clone()));
    }

    fn flush(&self) {
        if !self.flush_within(FLUSH_WAIT) {
            tracing::warn!("settings not written before exit");
        }
    }
}

/// The custom labels' file: a table per site (or page), each element's label in it.
const LABELS: &str = "labels.toml";
/// The saved PlaceMarkers' file: a list per page address.
const PLACEMARKERS: &str = "placemarkers.toml";
/// Excel's titles set, per workbook.
const EXCEL_TITLES: &str = "excel-titles.toml";
/// The saved Flexible Web rules' file: each with its name, where it applies and its
/// customizations.
const FLEXIBLE_WEB: &str = "flexible-web.toml";
const NOTIFICATION_RULES: &str = "notification-rules.toml";
/// Last Changed Settings' file: each change's place and setting, newest first.
const LAST_CHANGED: &str = "last-changed.toml";

impl SettingsFolder {
    /// The settings files in `folder` (the program says where).
    /// The custom labels kept (Insert+Ctrl+Tab). A missing or unreadable file is none, the
    /// second logged.
    pub fn load_labels(&self) -> okur_core::labels::CustomLabels {
        self.load_own(LABELS)
    }

    /// The PlaceMarkers saved (Ctrl+Shift+K), as [`Self::load_labels`].
    pub fn load_placemarkers(&self) -> okur_core::placemarkers::PlaceMarkers {
        self.load_own(PLACEMARKERS)
    }

    /// Excel's titles set (Insert+Ctrl+Alt+C and R), as [`Self::load_labels`].
    pub fn load_excel_titles(&self) -> okur_core::spreadsheet::WorkbookTitles {
        self.load_own(EXCEL_TITLES)
    }

    /// The Flexible Web rules saved (Insert+Space, then X), as [`Self::load_labels`].
    pub fn load_flexible_web_rules(&self) -> okur_core::flexible_web::Rules {
        self.load_own(FLEXIBLE_WEB)
    }

    /// The notification rules kept (Create Rule... in the Notification History), as
    /// [`Self::load_labels`].
    pub fn load_notification_rules(&self) -> okur_core::ui::notifications::NotificationRules {
        self.load_own(NOTIFICATION_RULES)
    }

    /// Last Changed Settings as kept, as [`Self::load_labels`].
    pub fn load_settings_history(&self) -> okur_core::ui::settings_tree::SavedHistory {
        self.load_own(LAST_CHANGED)
    }

    /// One of the files Okur writes itself; none when missing or unreadable. One that does not
    /// parse is set aside, logged, and kept ([`set_aside`]).
    fn load_own<T: serde::de::DeserializeOwned + Default>(&self, name: &str) -> T {
        let path = self.folder.join(name);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return T::default();
        };
        toml::from_str(&text).unwrap_or_else(|e| {
            let aside = set_aside(&path);
            tracing::warn!(?path, ?aside, error = %e, "file not read; set aside");
            T::default()
        })
    }

    /// Writes one of Okur's own files whole, through a temporary one: they are Okur's to
    /// write, `header` their comment.
    fn save_own<T: serde::Serialize>(&self, name: &str, header: &str, value: &T) {
        let write = || -> std::io::Result<()> {
            let text = toml::to_string(value).map_err(std::io::Error::other)?;
            std::fs::create_dir_all(&self.folder)?;
            write_whole(&self.folder.join(name), &format!("# {header}\n{text}"))
        };
        if let Err(e) = write() {
            tracing::warn!(folder = ?self.folder, file = name, error = %e, "not saved");
        }
    }
}

impl okur_core::labels::LabelStore for SettingsFolder {
    fn save(&self, labels: &okur_core::labels::CustomLabels) {
        self.save_own(
            LABELS,
            "Okur's custom labels (Insert+Ctrl+Tab), by site, then by element.",
            labels,
        );
    }
}

impl okur_core::spreadsheet::TitleStore for SettingsFolder {
    fn save(&self, titles: &okur_core::spreadsheet::WorkbookTitles) {
        self.save_own(
            EXCEL_TITLES,
            "Okur's Excel titles (Insert+Ctrl+Alt+C and R), by workbook: the row of column titles and the column of row titles.",
            titles,
        );
    }
}

impl okur_core::placemarkers::PlaceMarkerStore for SettingsFolder {
    fn save(&self, markers: &okur_core::placemarkers::PlaceMarkers) {
        self.save_own(
            PLACEMARKERS,
            "Okur's saved PlaceMarkers (Ctrl+Shift+K), by page address.",
            markers,
        );
    }
}

impl okur_core::flexible_web::RuleStore for SettingsFolder {
    fn save(&self, rules: &okur_core::flexible_web::Rules) {
        self.save_own(
            FLEXIBLE_WEB,
            "Okur's Flexible Web rules (Insert+Space, then X): where each applies, and what it hides.",
            rules,
        );
    }
}

impl okur_core::ui::notifications::NotificationRuleStore for SettingsFolder {
    fn save(&self, rules: &okur_core::ui::notifications::NotificationRules) {
        self.save_own(
            NOTIFICATION_RULES,
            "Okur's notification rules (Insert+Space, then N): the first a notification matches decides what is said of it.",
            rules,
        );
    }
}

/// A settings file's values; `None` when there is no file or it cannot be read (logged).
fn parse_values(text: &str) -> Option<Values> {
    let table: toml::Table = toml::from_str(text).ok()?;
    match serde_json::to_value(table) {
        Ok(Value::Object(values)) => Some(values),
        _ => None,
    }
}

fn read_values(path: &Path, report: &mut SettingsLoadReport) -> Option<Values> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            if let Some(values) = parse_values(&text) {
                if !SettingsLayers::layer_is_readable(&values) {
                    report.invalid += 1;
                }
                return Some(values);
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {}
        // Missing (including deliberately deleted) or inaccessible files
        // do not acquire authority from a stale sidecar.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            report.unavailable += 1;
            return None;
        }
    }
    let recovered = read_last_good(path).map(|(_, values)| values);
    if recovered.is_some() {
        report.recovered += 1;
        tracing::warn!("unreadable settings layer; using validated last-good copy");
    } else {
        report.unavailable += 1;
        tracing::warn!("unreadable settings layer; no validated recovery copy");
    }
    recovered
}

/// The names of the `.toml` files of `folder`, without the extension, unread.
fn file_names(folder: &Path) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if let Some(name) = path.file_stem().and_then(|name| name.to_str()).filter(|_| {
            path.extension()
                .is_some_and(|extension| extension == "toml")
        }) {
            names.push(name.to_lowercase());
        }
    }
    Ok(names)
}

/// The `.toml` files of `folder`, by name without the extension.
fn read_folder(folder: &Path, report: &mut SettingsLoadReport) -> Vec<(String, Values)> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => {
            report.unavailable += 1;
            return Vec::new();
        }
    };
    let mut layers = Vec::new();
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(_) => {
                report.unavailable += 1;
                continue;
            }
        };
        if !path
            .extension()
            .is_some_and(|extension| extension == "toml")
        {
            continue;
        }
        let Some(name) = path
            .file_stem()
            .and_then(|name| name.to_str())
            .map(str::to_lowercase)
        else {
            report.unavailable += 1;
            continue;
        };
        if let Some(values) = read_values(&path, report) {
            layers.push((name, values));
        }
    }
    layers.sort_by(|a, b| a.0.cmp(&b.0));
    layers
}

/// Makes `table` hold exactly `values`, leaving every value that did not change as it was
/// written, with its comments.
fn sync(table: &mut toml_edit::Table, values: &Values) {
    let names: Vec<String> = table.iter().map(|(name, _)| name.to_owned()).collect();
    for (index, name) in names.iter().enumerate() {
        if !values.get(name).is_none_or(Value::is_null) {
            continue;
        }
        // The comments above a removed value go to what follows it.
        let comments = table
            .key(name)
            .and_then(|key| key.leaf_decor().prefix())
            .and_then(|prefix| prefix.as_str())
            .filter(|prefix| prefix.contains('#'))
            .map(str::to_owned);
        table.remove(name);
        let Some(comments) = comments else {
            continue;
        };
        let next = names.iter().skip(index + 1).find(|n| table.contains_key(n));
        if let Some(next) = next {
            if let Some(next_table) = table.get_mut(next).and_then(|i| i.as_table_mut()) {
                let prefix = next_table
                    .decor()
                    .prefix()
                    .and_then(|p| p.as_str())
                    .unwrap_or_default()
                    .to_owned();
                next_table
                    .decor_mut()
                    .set_prefix(format!("{comments}{prefix}"));
            } else if let Some(mut key) = table.key_mut(next) {
                let prefix = key
                    .leaf_decor()
                    .prefix()
                    .and_then(|p| p.as_str())
                    .unwrap_or_default()
                    .to_owned();
                key.leaf_decor_mut()
                    .set_prefix(format!("{comments}{prefix}"));
            }
        }
    }
    for (name, value) in values {
        match value {
            Value::Null => {}
            Value::Object(inner) => {
                if !table.get(name).is_some_and(toml_edit::Item::is_table) {
                    // Implicit: a table holding only tables has no header of its own.
                    let mut new = toml_edit::Table::new();
                    new.set_implicit(true);
                    table.insert(name, toml_edit::Item::Table(new));
                }
                if let Some(inner_table) = table.get_mut(name).and_then(|i| i.as_table_mut()) {
                    sync(inner_table, inner);
                }
            }
            value => {
                let unchanged = table
                    .get(name)
                    .and_then(toml_edit::Item::as_value)
                    .is_some_and(|written| json_of(written) == *value);
                if unchanged {
                    continue;
                }
                let Some(mut new) = toml_of(value) else {
                    continue;
                };
                // In place, so that the key's comments and the value's own stay.
                match table.get_mut(name) {
                    Some(item) => {
                        if let Some(old) = item.as_value() {
                            *new.decor_mut() = old.decor().clone();
                        }
                        *item = toml_edit::Item::Value(new);
                    }
                    None => {
                        table.insert(name, toml_edit::Item::Value(new));
                    }
                }
            }
        }
    }
}

/// A setting's value in TOML (TOML has no null: a null is not written).
fn toml_of(value: &Value) -> Option<toml_edit::Value> {
    Some(match value {
        Value::Null => return None,
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.into(),
            None => n.as_f64()?.into(),
        },
        Value::String(s) => s.as_str().into(),
        Value::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items.iter().filter_map(toml_of) {
                array.push(item);
            }
            toml_edit::Value::Array(array)
        }
        Value::Object(fields) => {
            let mut inline = toml_edit::InlineTable::new();
            for (name, field) in fields {
                if let Some(field) = toml_of(field) {
                    inline.insert(name, field);
                }
            }
            toml_edit::Value::InlineTable(inline)
        }
    })
}

/// A written TOML value as a setting's value, to tell whether it changed.
fn json_of(value: &toml_edit::Value) -> Value {
    match value {
        toml_edit::Value::String(s) => Value::String(s.value().clone()),
        toml_edit::Value::Integer(i) => Value::from(*i.value()),
        toml_edit::Value::Float(f) => Value::from(*f.value()),
        toml_edit::Value::Boolean(b) => Value::Bool(*b.value()),
        toml_edit::Value::Datetime(d) => Value::String(d.value().to_string()),
        toml_edit::Value::Array(items) => Value::Array(items.iter().map(json_of).collect()),
        toml_edit::Value::InlineTable(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, field)| (name.to_owned(), json_of(field)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use okur_core::settings::{Punctuation, Settings, TypingEcho};
    use okur_core::settings_layers::Scope;

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("okur-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// One of Okur's own files that does not parse is set aside as it is read, and the next
    /// save writes a new one beside it.
    #[test]
    fn an_unreadable_own_file_is_kept_aside() {
        let root = folder("unreadable");
        let files = SettingsFolder::at(&root);
        assert!(std::fs::create_dir_all(&root).is_ok());
        let labels = root.join(LABELS);
        assert!(std::fs::write(&labels, "[sites\nbroken = ").is_ok());
        assert_eq!(
            files.load_labels(),
            okur_core::labels::CustomLabels::default()
        );
        okur_core::labels::LabelStore::save(&files, &okur_core::labels::CustomLabels::default());
        let entries: Vec<String> = std::fs::read_dir(&root)
            .map(|dir| {
                dir.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let aside: Vec<&String> = entries
            .iter()
            .filter(|name| name.starts_with("labels.toml.unreadable-"))
            .collect();
        assert_eq!(aside.len(), 1, "{entries:?}");
        let kept = aside
            .first()
            .map(|name| std::fs::read_to_string(root.join(name)).unwrap_or_default());
        assert_eq!(kept.as_deref(), Some("[sites\nbroken = "));
        assert!(entries.contains(&LABELS.to_owned()), "{entries:?}");
        assert!(
            !entries.iter().any(|name| name.ends_with(".tmp")),
            "{entries:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Okur's own files handed to the background store are written off the caller's thread,
    /// the newest of each, and are in the folder once it is flushed.
    #[test]
    fn the_background_store_writes_own_files() {
        use okur_core::labels::LabelStore;
        let root = folder("background-own");
        let store = BackgroundStore::new(SettingsFolder::at(&root));
        let empty = okur_core::labels::CustomLabels::default();
        LabelStore::save(&store, &empty);
        LabelStore::save(&store, &empty);
        // Waited for as long as a loaded machine needs: the exit's short wait failed under the
        // whole suite's load (the gate, 2026-11-07), as the settings' test once did.
        assert!(store.flush_within(std::time::Duration::from_secs(30)));
        assert!(root.join(LABELS).exists());
        assert_eq!(SettingsFolder::at(&root).load_labels(), empty);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn paused_settings_writer_keeps_only_latest_snapshots() {
        let (wake, waiting) = std::sync::mpsc::sync_channel(1);
        let store = BackgroundStore {
            wake,
            pending: Arc::new((
                Mutex::new(PendingWrites::default()),
                std::sync::Condvar::new(),
            )),
            folder: SettingsFolder::at(folder("paused")),
            started: true,
        };
        for _ in 0..10000 {
            store.save(&SettingsLayers::default());
            store.own(LABELS, (), |_, _| {});
        }
        assert!(waiting.try_recv().is_ok());
        assert!(waiting.try_recv().is_err());
        let state = store.pending.0.lock();
        assert!(state.is_ok());
        let Ok(state) = state else {
            return;
        };
        assert!(state.layers.is_some());
        assert_eq!(state.own.len(), 1);
        assert_eq!(state.submitted, 20000);
        drop(state);
        assert!(!store.flush_within(std::time::Duration::from_millis(1)));
    }

    /// The settings handed to the background store are in the files once it is flushed, the
    /// newest of them.
    #[test]
    fn the_background_store_writes_the_newest_settings() {
        let root = folder("background");
        let store = BackgroundStore::new(SettingsFolder::at(&root));
        let mut layers = SettingsLayers::default();
        let before = layers.resolve(None, None);
        for rate in [3, 6] {
            let mut after = before.clone();
            after.voice.rate = rate;
            let mut changed = layers.clone();
            changed.change(&Scope::Global, &before, &after, None);
            store.save(&changed);
            layers = changed;
        }
        // Waited for, however loaded the machine: the exit's two seconds were not always
        // enough under the whole suite.
        assert!(store.flush_within(std::time::Duration::from_secs(30)));
        assert_eq!(SettingsFolder::at(&root).load(), layers);
        assert_eq!(
            SettingsFolder::at(&root)
                .load()
                .resolve(None, None)
                .voice
                .rate,
            6
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Each layer is saved in its own file with only its changes, and read back the same.
    #[test]
    fn layers_survive_a_save() {
        let root = folder("layers");
        let files = SettingsFolder::at(&root);
        assert_eq!(files.load(), SettingsLayers::default());
        let mut layers = SettingsLayers::default();
        let before = layers.resolve(None, None);
        let mut after = before.clone();
        after.typing_echo = TypingEcho::None;
        after.voice.rate = 4;
        layers.change(&Scope::Global, &before, &after, None);
        let before = layers.resolve(Some("notepad"), None);
        let mut after = before.clone();
        after.voice.punctuation = Punctuation::All;
        layers.change(&Scope::Application("notepad".into()), &before, &after, None);
        let before = layers.resolve(Some("chrome"), Some("example.org"));
        let mut after = before.clone();
        after.forms_mode = okur_core::settings::FormsMode::Manual;
        layers.change(
            &Scope::Site("example.org".into()),
            &before,
            &after,
            Some("chrome"),
        );
        files.save(&layers);
        assert_eq!(files.load(), layers);
        let global = std::fs::read_to_string(root.join("settings.toml")).unwrap_or_default();
        assert!(global.contains("typing_echo = \"none\""), "{global}");
        assert!(global.contains("[voice]\nrate = 4"), "{global}");
        let notepad =
            std::fs::read_to_string(root.join("applications/notepad.toml")).unwrap_or_default();
        assert!(
            notepad.contains("[voice]\npunctuation = \"all\""),
            "{notepad}"
        );
        assert!(root.join("sites/example.org.toml").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A save writes only the files whose values changed: one application's file is not
    /// written again for a change to all applications', and an emptied one is still emptied.
    /// Every file was read and rewritten at each Apply (performance review 2026-10-25,
    /// finding 7).
    #[test]
    fn a_save_writes_only_what_changed() {
        let root = folder("only-changed");
        let files = SettingsFolder::at(&root);
        let mut layers = SettingsLayers::default();
        let before = layers.resolve(Some("notepad"), None);
        let mut after = before.clone();
        after.voice.punctuation = Punctuation::All;
        layers.change(&Scope::Application("notepad".into()), &before, &after, None);
        files.save(&layers);
        let notepad = root.join("applications/notepad.toml");
        // Notepad's file edited by hand while Okur runs: a save for another layer leaves it as
        // it is, where it wrote Okur's value back over the user's.
        let mine = "# my Notepad\n[voice]\npunctuation = \"none\"\n";
        let _ = std::fs::write(&notepad, mine);
        let before = layers.resolve(None, None);
        let mut after = before.clone();
        after.voice.rate = 4;
        layers.change(&Scope::Global, &before, &after, None);
        files.save(&layers);
        assert_eq!(
            std::fs::read_to_string(&notepad).unwrap_or_default(),
            mine,
            "Notepad's layer did not change, and its file was written again"
        );
        let global = std::fs::read_to_string(root.join("settings.toml")).unwrap_or_default();
        assert!(global.contains("rate = 4"), "{global}");
        // Notepad's layer emptied: its file, listed without being read, loses the value.
        layers.applications.remove("notepad");
        files.save(&layers);
        let emptied = std::fs::read_to_string(&notepad).unwrap_or_default();
        assert!(!emptied.contains("punctuation"), "{emptied}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Custom labels are saved in labels.toml and read back the same.
    #[test]
    fn labels_survive_a_save() {
        use okur_core::labels::{CustomLabels, LabelStore};
        let root = folder("labels");
        let files = SettingsFolder::at(&root);
        assert_eq!(files.load_labels(), CustomLabels::default());
        let mut labels = CustomLabels::default();
        labels
            .places
            .entry("library.example".into())
            .or_default()
            .insert("id pickup-branch".into(), "lamp".into());
        LabelStore::save(&files, &labels);
        assert_eq!(files.load_labels(), labels);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Excel's titles are kept in excel-titles.toml and read back the same.
    #[test]
    fn excel_titles_survive_a_save() {
        use okur_core::spreadsheet::{SheetTitles, TitleStore, WorkbookTitles};
        let root = folder("excel-titles");
        let files = SettingsFolder::at(&root);
        assert_eq!(files.load_excel_titles(), WorkbookTitles::default());
        let mut titles = WorkbookTitles::default();
        titles.workbooks.insert(
            "Hours.xlsx".into(),
            SheetTitles {
                row: Some(1),
                column: Some(1),
                ..SheetTitles::default()
            },
        );
        titles.workbooks.insert(
            "Totals.xlsx".into(),
            SheetTitles {
                row: None,
                column: Some(2),
                ..SheetTitles::default()
            },
        );
        TitleStore::save(&files, &titles);
        assert!(root.join("excel-titles.toml").exists());
        assert_eq!(files.load_excel_titles(), titles);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Saved PlaceMarkers are kept in placemarkers.toml and read back the same.
    #[test]
    fn placemarkers_survive_a_save() {
        use okur_core::placemarkers::{PlaceMarker, PlaceMarkerStore, PlaceMarkers};
        let root = folder("placemarkers");
        let files = SettingsFolder::at(&root);
        assert_eq!(files.load_placemarkers(), PlaceMarkers::default());
        let mut markers = PlaceMarkers::default();
        markers.add(
            "file:///C:/corpus/fixtures/placemarkers.html",
            PlaceMarker {
                name: "Water in a closed bottle".into(),
                offset: 120,
                anchor: None,
                domain: false,
            },
        );
        PlaceMarkerStore::save(&files, &markers);
        assert!(root.join("placemarkers.toml").exists());
        assert_eq!(files.load_placemarkers(), markers);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Saved Flexible Web rules are kept in flexible-web.toml and read back the same.
    #[test]
    fn flexible_web_rules_survive_a_save() {
        use okur_core::flexible_web::{
            Action, Area, Customization, Kind, Place, Rule, RuleStore, Rules,
        };
        let root = folder("flexible-web");
        let files = SettingsFolder::at(&root);
        assert_eq!(files.load_flexible_web_rules(), Rules::default());
        let hide = |kind, text: Option<&str>| Customization {
            action: Action::Hide,
            kind,
            text: text.map(str::to_owned),
            id: Some("events".into()),
            place: Place::FromTop(1),
        };
        let mut rules = Rules::default();
        rules.save(
            Rule {
                name: "Okur lab rule".into(),
                customizations: vec![
                    hide(Kind::Region("complementary".into()), Some("Advertisement")),
                    hide(Kind::Heading(1), None),
                ],
            },
            Area::Page("file:///C:/corpus/fixtures/flexible-web.html".into()),
        );
        rules.save(
            Rule {
                name: "Everywhere".into(),
                customizations: Vec::new(),
            },
            Area::Global,
        );
        rules.set("Okur lab rule", Area::Site("localhost".into()), false);
        RuleStore::save(&files, &rules);
        assert!(root.join("flexible-web.toml").exists());
        assert_eq!(files.load_flexible_web_rules(), rules);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Notification rules are kept in notification-rules.toml and read back the same.
    #[test]
    fn notification_rules_survive_a_save() {
        use okur_core::ui::notifications::{
            NotificationRuleStore, NotificationRules, Rule, RuleType, SpeechAction,
        };
        let root = folder("notification-rules");
        let files = SettingsFolder::at(&root);
        assert_eq!(
            files.load_notification_rules(),
            NotificationRules::default()
        );
        let rules = NotificationRules {
            enabled: false,
            rules: vec![Rule {
                name: "Mail".into(),
                kind: RuleType::BeginsWith,
                text: "New notification from Mail".into(),
                sender: Some("Mail".into()),
                speech: SpeechAction::Mute,
                braille: 1,
                hidden: true,
                shortened: String::new(),
                sound: String::new(),
                enabled: false,
            }],
        };
        NotificationRuleStore::save(&files, &rules);
        assert!(root.join("notification-rules.toml").exists());
        assert_eq!(files.load_notification_rules(), rules);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A user's comments and order stay when Okur changes a value; a value set back to the
    /// default leaves the file.
    #[test]
    fn comments_stay() {
        let root = folder("comments");
        let _ = std::fs::create_dir_all(&root);
        let _ = std::fs::write(
            root.join("settings.toml"),
            "# mine\ntyping_echo = \"none\" # quiet typing\n\n[voice]\n# fast\nrate = 6\n",
        );
        let files = SettingsFolder::at(&root);
        let mut layers = files.load();
        assert_eq!(layers.resolve(None, None).voice.rate, 6);
        let before = layers.resolve(None, None);
        let mut after = before.clone();
        after.voice.rate = 8;
        after.typing_echo = Settings::default().typing_echo;
        layers.change(&Scope::Global, &before, &after, None);
        files.save(&layers);
        let text = std::fs::read_to_string(root.join("settings.toml")).unwrap_or_default();
        assert_eq!(text, "# mine\n\n[voice]\n# fast\nrate = 8\n");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Last Changed Settings is read back as it was written, newest first.
    #[test]
    fn the_settings_history_is_kept() {
        use okur_core::ui::settings_tree::{SavedChange, SavedHistory};
        let root = folder("history");
        let files = SettingsFolder::at(&root);
        assert_eq!(files.load_settings_history(), SavedHistory::default());
        let history = SavedHistory {
            changed: vec![
                SavedChange {
                    application: Some("notepad".into()),
                    site: None,
                    setting: "typing_echo".into(),
                },
                SavedChange {
                    application: None,
                    site: None,
                    setting: "voice.rate".into(),
                },
            ],
        };
        files.save_history(&history);
        assert_eq!(files.load_settings_history(), history);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_persisted_voice_override_preserves_usable_settings_on_restart() -> std::io::Result<()>
    {
        let root = folder("invalid-voice");
        std::fs::create_dir_all(root.join("applications"))?;
        std::fs::write(root.join(GLOBAL), "[voice]\nrate = 4\nvolume = 65\n")?;
        let path = root.join("applications/notepad.toml");
        let original = "[voice]\nrate = 99\nvolume = 80\n";
        std::fs::write(&path, original)?;
        let files = SettingsFolder::at(&root);
        let mut layers = files.load();
        let before = layers.resolve(Some("notepad"), None);
        assert_eq!(before.voice.rate, 4);
        assert_eq!(before.voice.volume, 80);
        let mut after = before.clone();
        after.voice.rate = -3;
        layers.change(&Scope::Application("notepad".into()), &before, &after, None);
        files.save(&layers);
        let restarted = SettingsFolder::at(&root).load();
        assert_eq!(restarted.resolve(None, None).voice.rate, 4);
        assert_eq!(restarted.resolve(Some("notepad"), None).voice.rate, -3);
        assert_eq!(restarted.resolve(Some("notepad"), None).voice.volume, 80);
        assert!(!std::fs::read_to_string(&path)?.contains("99"));
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn last_good_recovery_preserves_original_and_allows_explicit_save() -> std::io::Result<()> {
        let root = folder("last-good");
        let files = SettingsFolder::at(&root);
        let mut layers = SettingsLayers::default();
        let before = layers.resolve(None, None);
        let mut after = before.clone();
        after.voice.rate = 4;
        after.voice.volume = 65;
        layers.change(&Scope::Global, &before, &after, None);
        files.save(&layers);
        let primary = root.join(GLOBAL);
        let backup = last_good_path(&primary);
        assert_eq!(std::fs::read(&primary)?, std::fs::read(&backup)?);
        // Simulate a corrupt original and an abandoned, incomplete temporary
        // save. Neither is accepted as configuration on restart.
        let corrupt = b"[voice\nrate = ";
        std::fs::write(&primary, corrupt)?;
        let abandoned = root.join("settings.toml.tmp-interrupted");
        std::fs::write(&abandoned, "[voice]\nrate = 10")?;
        let restarted = SettingsFolder::at(&root);
        let mut recovered = restarted.load();
        assert_eq!(
            restarted.take_load_report(),
            Some(SettingsLoadReport {
                recovered: 1,
                ..SettingsLoadReport::default()
            })
        );
        assert_eq!(restarted.take_load_report(), None);
        let before = recovered.resolve(None, None);
        assert_eq!(before.voice.rate, 4);
        assert_eq!(before.voice.volume, 65);
        assert_eq!(std::fs::read(&primary)?, corrupt);
        let mut after = before.clone();
        after.voice.rate = -3;
        recovered.change(&Scope::Global, &before, &after, None);
        restarted.save(&recovered);
        assert_eq!(
            restarted.take_save_report(),
            Some(SettingsSaveReport {
                saved: 1,
                ..SettingsSaveReport::default()
            })
        );
        assert_eq!(
            SettingsFolder::at(&root).load().resolve(None, None).voice,
            after.voice
        );
        assert_eq!(std::fs::read(&primary)?, std::fs::read(&backup)?);
        let originals: Vec<_> = std::fs::read_dir(&root)?
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.toml.unreadable-")
            })
            .collect();
        assert_eq!(originals.len(), 1);
        if let Some(original) = originals.first() {
            assert_eq!(std::fs::read(original.path())?, corrupt);
        }
        assert!(abandoned.exists());
        std::fs::remove_file(&primary)?;
        // Explicit deletion is not silently undone by an old backup.
        assert_eq!(
            SettingsFolder::at(&root).load().resolve(None, None).voice,
            Settings::default().voice
        );
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn failed_snapshot_replacement_does_not_overwrite_last_good() -> std::io::Result<()> {
        let root = folder("last-good-failed-replacement");
        let files = SettingsFolder::at(&root);
        let mut layers = SettingsLayers::default();
        let before = layers.resolve(None, None);
        let mut after = before.clone();
        after.voice.rate = 3;
        layers.change(&Scope::Global, &before, &after, None);
        files.save(&layers);
        let primary = root.join(GLOBAL);
        let backup = last_good_path(&primary);
        let original = std::fs::read(&backup)?;
        // An existing directory cannot be atomically replaced by a file.
        // Exercise the actual snapshot rename failure without permission
        // changes or a fabricated write-success receipt.
        let blocked = root.join("blocked.toml");
        std::fs::create_dir(&blocked)?;
        assert!(write_layer_snapshot(&blocked, "[voice]\nrate = 9").is_err());
        assert!(blocked.is_dir());
        assert_eq!(std::fs::read(&primary)?, original);
        assert_eq!(std::fs::read(&backup)?, original);
        assert!(!std::fs::read_dir(&root)?
            .filter_map(Result::ok)
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with("blocked.toml.tmp-")));
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn primary_commit_with_backup_failure_is_distinct_and_revert_is_not_skipped(
    ) -> std::io::Result<()> {
        let root = folder("backup-failure");
        let files = SettingsFolder::at(&root);
        let before = Settings::default();
        let mut first = before.clone();
        first.voice.rate = 3;
        let first_layers = SettingsLayers::with_global(&first);
        files.save(&first_layers);
        assert_eq!(
            files.take_save_report(),
            Some(SettingsSaveReport {
                saved: 1,
                ..SettingsSaveReport::default()
            })
        );
        let backup = last_good_path(&root.join(GLOBAL));
        std::fs::remove_file(&backup)?;
        std::fs::create_dir(&backup)?;
        let mut next = first.clone();
        next.voice.rate = 6;
        files.save(&SettingsLayers::with_global(&next));
        assert_eq!(
            files.take_save_report(),
            Some(SettingsSaveReport {
                saved: 1,
                recovery_copy_failed: 1,
                ..SettingsSaveReport::default()
            })
        );
        assert_eq!(
            SettingsFolder::at(&root)
                .load()
                .resolve(None, None)
                .voice
                .rate,
            6
        );
        // A previously known value is not evidence that it still holds.
        std::fs::remove_dir(&backup)?;
        files.save(&first_layers);
        assert_eq!(
            files.take_save_report(),
            Some(SettingsSaveReport {
                saved: 1,
                ..SettingsSaveReport::default()
            })
        );
        assert_eq!(
            SettingsFolder::at(&root)
                .load()
                .resolve(None, None)
                .voice
                .rate,
            3
        );
        assert_eq!(std::fs::read(&backup)?, std::fs::read(root.join(GLOBAL))?);
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn background_writer_completion_does_not_claim_failed_primary_saved() -> std::io::Result<()> {
        let root = folder("writer-receipt");
        std::fs::create_dir_all(root.join(GLOBAL))?;
        let store = BackgroundStore::new(SettingsFolder::at(&root));
        let mut settings = Settings::default();
        settings.voice.rate = 4;
        store.save(&SettingsLayers::with_global(&settings));
        assert!(store.flush_within(std::time::Duration::from_secs(30)));
        assert_eq!(
            store.take_save_report(),
            Some(SettingsSaveReport {
                failed: 1,
                ..SettingsSaveReport::default()
            })
        );
        assert_eq!(store.take_save_report(), None);
        assert!(root.join(GLOBAL).is_dir());
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn superseded_layer_receipt_cannot_report_success_for_newer_save() {
        let mut state = PendingWrites {
            layer_generation: 7,
            ..PendingWrites::default()
        };
        state.complete_layers(
            6,
            SettingsSaveReport {
                saved: 1,
                ..SettingsSaveReport::default()
            },
        );
        assert_eq!(state.layer_report, None);
        let current = SettingsSaveReport {
            failed: 1,
            ..SettingsSaveReport::default()
        };
        state.complete_layers(7, current);
        assert_eq!(state.layer_report, Some(current));
    }

    #[test]
    fn partial_original_preservation_failure_keeps_original_and_no_receipt() -> std::io::Result<()>
    {
        use std::io::Write;
        let root = folder("preserve-failure");
        std::fs::create_dir_all(&root)?;
        let primary = root.join(GLOBAL);
        let backup = last_good_path(&primary);
        let original = b"[voice\nrate = ";
        std::fs::write(&primary, original)?;
        std::fs::write(&backup, "[voice]\nrate = 3")?;
        let mut settings = Settings::default();
        settings.voice.rate = 5;
        let layers = SettingsLayers::with_global(&settings);
        let result =
            SettingsFolder::write_with_preservation(&primary, &layers.global, "", |path, _| {
                preserve_original_with(path, |file| {
                    file.write_all(b"[voice")?;
                    Err(std::io::Error::other("injected preservation failure"))
                })
            });
        assert_eq!(result, Err(LayerFailure::Preservation));
        assert_eq!(std::fs::read(&primary)?, original);
        assert_eq!(std::fs::read_to_string(&backup)?, "[voice]\nrate = 3");
        assert_eq!(std::fs::read_dir(&root)?.count(), 2);
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn invalid_last_good_is_not_used_or_overwritten() -> std::io::Result<()> {
        let root = folder("invalid-last-good");
        std::fs::create_dir_all(&root)?;
        let primary = root.join(GLOBAL);
        let backup = last_good_path(&primary);
        std::fs::write(&primary, "[voice")?;
        std::fs::write(&backup, "[voice]\nrate = 99")?;
        let files = SettingsFolder::at(&root);
        let mut layers = files.load();
        let before = layers.resolve(None, None);
        assert_eq!(before, Settings::default());
        let mut after = before.clone();
        after.voice.rate = 4;
        layers.change(&Scope::Global, &before, &after, None);
        files.save(&layers);
        assert_eq!(std::fs::read_to_string(&primary)?, "[voice");
        assert_eq!(std::fs::read_to_string(&backup)?, "[voice]\nrate = 99");
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    /// A file Okur cannot read is left out, and the others still count.
    #[test]
    fn an_unreadable_file_is_left_out() {
        let root = folder("broken");
        let _ = std::fs::create_dir_all(root.join("applications"));
        let _ = std::fs::write(root.join("settings.toml"), "typing_echo = \"none\"\n");
        let _ = std::fs::write(root.join("applications/notepad.toml"), "voice = [\n");
        let layers = SettingsFolder::at(&root).load();
        assert_eq!(layers.resolve(None, None).typing_echo, TypingEcho::None);
        assert!(layers.applications.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
