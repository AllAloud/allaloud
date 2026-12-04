//! Structural adapter for the existing tests/windows/migration_evidence.py.
//! Never synthesize independent application journal IDs from reader events.
use super::*;
use okur_core::semantic_contract::SourceRef;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LabEvidenceError {
    WrongSource,
    MissingIndependentEffect,
    ContradictoryEffect,
    InvalidFixtureEventIds,
}

/// The command member of the existing schema-1 lab envelope. The Windows
/// harness owns run/attempt/build identity, independent plan/journal and
/// acoustic status. This is not a frozen production telemetry schema.
#[derive(Debug, serde::Serialize)]
pub struct LabCommandEvidence {
    pub command_id: String,
    pub scope_id: String,
    pub scope_revision: u64,
    pub outcome: &'static str,
    pub action_outcome: &'static str,
    pub fixture_event_ids: Vec<String>,
    pub protected: bool,
    pub provider_id: String,
    pub source_id: String,
}

impl LabCommandEvidence {
    /// An independent fixture correlator must supply the actual observed
    /// source and its fixture journal event IDs, if any. The runtime
    /// cannot validate their independent provenance; the existing lab
    /// validator checks them against the independent journal and plan.
    /// No content, raw key, native pointer, or synthetic effect ID.
    pub fn normalize(
        record: &TerminalRecord,
        source: SourceRef,
        fixture_event_ids: &[String],
    ) -> Result<Self, LabEvidenceError> {
        let eligibility = record.intent.snapshot.eligibility;
        let scope = eligibility.native.scope;
        let provider = scope.provider.ok_or(LabEvidenceError::WrongSource)?;
        if source.session != scope.session || source.provider != Some(provider) {
            return Err(LabEvidenceError::WrongSource);
        }
        // A typed query route has actual registered acquisition sources.
        // If such evidence exists, require correlation to one of them.
        let mut sources = record
            .scalar_queries
            .iter()
            .flatten()
            .filter_map(|r| r.source)
            .peekable();
        if sources.peek().is_some() && !sources.any(|s| s == source) {
            return Err(LabEvidenceError::WrongSource);
        }
        // Laboratory exports are bounded and reject malformed identifiers.
        if fixture_event_ids.len() > 16
            || fixture_event_ids
                .iter()
                .any(|id| id.is_empty() || id.len() > 128)
            || fixture_event_ids
                .iter()
                .enumerate()
                .any(|(i, id)| fixture_event_ids.iter().take(i).any(|other| other == id))
        {
            return Err(LabEvidenceError::InvalidFixtureEventIds);
        }
        let outcome = match record.outcome {
            TerminalOutcome::Completed => "executed",
            TerminalOutcome::CancelledBeforeExecution | TerminalOutcome::CancelledStop => {
                "cancelled"
            }
            TerminalOutcome::CancelledStale => "invalidated",
            TerminalOutcome::Unsupported => "rejected",
            TerminalOutcome::Failed => "failed",
            TerminalOutcome::OutcomeUnknown => "unknown",
        };
        let action_outcome = match record.native {
            Some(native) if native.operation != NativeOperation::Query => match native.terminal {
                Some(RequestTerminal::ActionObserved(_))
                    if record.outcome == TerminalOutcome::Completed =>
                {
                    if fixture_event_ids.is_empty() {
                        return Err(LabEvidenceError::MissingIndependentEffect);
                    }
                    "applied"
                }
                Some(RequestTerminal::CancelledBeforeDispatch | RequestTerminal::Rejected(_)) => {
                    "not-applied"
                }
                _ => "unknown",
            },
            Some(_) => "not-applied",
            None if matches!(
                record.outcome,
                TerminalOutcome::CancelledBeforeExecution
                    | TerminalOutcome::CancelledStop
                    | TerminalOutcome::CancelledStale
                    | TerminalOutcome::Unsupported
            ) || crate::command_profile::fixture_read_command(record.intent.command)
                || record.intent.command == &Command::PassKeyThrough =>
            {
                "not-applied"
            }
            None => "unknown",
        };
        if !fixture_event_ids.is_empty() && action_outcome != "applied" {
            return Err(LabEvidenceError::ContradictoryEffect);
        }
        // C1 generation, not a replay node ID or raw native handle. The
        // scope tuple is original committed authority; the independent
        // lab plan must use this same mapping for its exact attempt.
        let scope_id = format!(
            "{}/{}/{}/{}/{}/{}/{}",
            scope.session.get(),
            provider.get(),
            scope.process.map_or(0, |id| id.get()),
            scope.window.map_or(0, |id| id.get()),
            scope.root.map_or(0, |id| id.get()),
            scope.document.map_or(0, |id| id.get()),
            scope.focus.map_or(0, |id| id.get())
        );
        Ok(Self {
            command_id: record.id.get().to_string(),
            scope_id,
            scope_revision: eligibility.lease.generation,
            outcome,
            action_outcome,
            fixture_event_ids: fixture_event_ids.to_vec(),
            protected: matches!(
                eligibility.lease.context.sensitivity,
                Sensitivity::Protected | Sensitivity::Unknown
            ),
            provider_id: provider.get().to_string(),
            source_id: source.source.get().to_string(),
        })
    }
}
