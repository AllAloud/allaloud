//! What runs the screen reader on every system: the ports a platform's driver implements (its
//! keyboard hook, its accessibility events, its synthesizers), with the headless mocks that
//! stand in for them in tests (`docs/references/crate-structure-proposal.md`, §13.1, step 4).
//! No platform API is called here.

#[cfg(feature = "multilingual-routing")]
pub mod document_sync;
pub mod error;
pub mod events;
pub mod hook;
pub mod host;
#[cfg(feature = "multilingual-routing")]
pub mod l10n;
#[cfg(feature = "multilingual-routing")]
pub mod lifecycle;
pub mod logging;
#[cfg(feature = "multilingual-routing")]
pub mod native_reader;
#[cfg(feature = "multilingual-routing")]
pub mod object_review;
pub mod session;
#[cfg(feature = "multilingual-routing")]
pub mod settings_controller;
pub mod settings_file;
pub mod speech;
pub mod synthesizer;
pub mod ui_host;
#[cfg(feature = "multilingual-routing")]
pub mod web_dialogs;

pub use error::RuntimeError;
pub use events::{EventSink, EventSource, MockEventSource};
pub use hook::{HookCallback, KeyboardHook, MockKeyboardHook};
pub use session::{
    bounded_event_channel, AdmittedEvent, BoundedEventIngress, BoundedEventReceiver,
    IngressOutcome, LatencyRing, LatencySummary, SessionGate, DEFAULT_EVENT_CAPACITY,
};
pub use speech::{
    SilentSynthesizers, SpeechIdle, SpeechLog, SpeechLogEntry, SpeechLogKind, SpeechThread,
    TtsManager,
};
pub use synthesizer::{NoSpeechEngine, SynthesizerFactory, TtsEngine, TtsError, VoiceInfo};
