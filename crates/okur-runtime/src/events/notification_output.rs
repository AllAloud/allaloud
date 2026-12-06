//! Isolated native observation/output fixture. Uses the actual existing
//! bounded C1 ingress and sole receiver; no production engine, keyboard
//! route, extra queue, or replacement notification rules.
use super::*;
use crate::speech::output_port::{
    FencedSpeechPreparation, ObservationCapture, OriginIdentity, OutputOrigin, OutputPort,
    OutputTag, Priority, Route,
};
use crate::speech::TtsManager;

/// The sole consumer of a fresh isolated C1 lane. The native fixture
/// registers actual source/context evidence and the existing W2 owner
/// on its sink. Never attach this receiver beside the live host.
pub struct IsolatedNotificationReduction {
    sink: EventSink,
    receiver: EventReceiver,
}

impl IsolatedNotificationReduction {
    pub fn new(on_fault: impl Fn() + Send + Sync + 'static) -> Self {
        let (sink, receiver) = EventSink::bounded(8, on_fault);
        Self { sink, receiver }
    }

    pub fn sink(&self) -> &EventSink {
        &self.sink
    }

    /// The retained item borrows this sole reducer. Do not dequeue
    /// another until the original presentation is committed or dropped.
    /// The existing ingress reservation remains charged throughout.
    pub async fn next(&mut self) -> Result<Option<NotificationReceipt<'_>>, ErrorCode> {
        let Some(item) = self.receiver.recv_scoped().await else {
            return Ok(None);
        };
        if !matches!(
            item.event,
            AccessibilityEvent::AppNotification { .. } | AccessibilityEvent::LiveRegion(_)
        ) || item.live_metadata.is_none()
        {
            return Err(ErrorCode::Unsupported);
        }
        Ok(Some(NotificationReceipt {
            sink: &self.sink,
            item,
        }))
    }
}

impl Drop for IsolatedNotificationReduction {
    fn drop(&mut self) {
        // Logical retirement, never certification of actual native drain.
        self.sink.retire_on_shutdown();
    }
}

/// Opaque receiver-validated item. Identity comes only from the
/// original C1 receiver, never a native caller-constructed receipt.
pub struct NotificationReceipt<'a> {
    sink: &'a EventSink,
    item: QueuedEvent,
}

impl<'a> NotificationReceipt<'a> {
    pub fn metadata(&self) -> Result<(LiveMetadata, Option<LiveMetadata>), ErrorCode> {
        Ok((
            self.item.live_metadata.ok_or(ErrorCode::Stale)?,
            self.item.paired_region.as_ref().map(|pair| pair.first),
        ))
    }

    /// Retain both original captures together with the actual charged
    /// ingress item. No refreshed capture or second queue on contention.
    pub fn pending_bind(
        self,
        capture: ObservationCapture,
        paired: Option<ObservationCapture>,
    ) -> PendingNotificationBinding<'a> {
        PendingNotificationBinding {
            receipt: self,
            capture,
            paired,
        }
    }

    /// Native owner supplies BOTH exact pre-acquisition capture tickets
    /// when positive C1 correlation created a pair. No fresh capture
    /// after dequeue or text/timing correlation. The existing reduction
    /// guard and final W2 fence remain authoritative.
    pub fn bind(
        mut self,
        capture: ObservationCapture,
        paired: Option<ObservationCapture>,
    ) -> Result<NotificationPresentation<'a>, ErrorCode> {
        let guard = self.sink.begin_reduction(
            self.item.live_generation.ok_or(ErrorCode::Stale)?,
            self.item.scope,
        )?;
        let receipt = self.item.take_output_receipt().ok_or(ErrorCode::Stale)?;
        let origin = capture.admitted(receipt, paired)?;
        drop(guard);
        if self.sink.is_closed() {
            return Err(ErrorCode::Stale);
        }
        Ok(NotificationPresentation {
            _sink: self.sink,
            item: self.item,
            origin,
            committed: false,
        })
    }
}

/// The sole reducer remains borrowed until the exact original binding
/// succeeds or is explicitly abandoned. A nonblocking Busy returns
/// all original ownership intact, with the ingress charge retained.
#[must_use = "retain original binding on Busy or explicitly abandon"]
pub struct PendingNotificationBinding<'a> {
    receipt: NotificationReceipt<'a>,
    capture: ObservationCapture,
    paired: Option<ObservationCapture>,
}

#[allow(clippy::large_enum_variant)]
pub enum NotificationBindStep<'a> {
    Busy(PendingNotificationBinding<'a>),
    Ready(NotificationPresentation<'a>),
}

impl<'a> PendingNotificationBinding<'a> {
    pub fn try_bind(self) -> Result<NotificationBindStep<'a>, ErrorCode> {
        let Self {
            mut receipt,
            capture,
            paired,
        } = self;
        let sink = receipt.sink;
        let guard = match sink.try_begin_reduction(
            receipt.item.live_generation.ok_or(ErrorCode::Stale)?,
            receipt.item.scope,
        ) {
            Ok(guard) => guard,
            Err(ErrorCode::Busy) => {
                return Ok(NotificationBindStep::Busy(Self {
                    receipt,
                    capture,
                    paired,
                }))
            }
            Err(error) => return Err(error),
        };
        let admitted = receipt.item.take_output_receipt().ok_or(ErrorCode::Stale)?;
        let origin = capture.admitted(admitted, paired)?;
        drop(guard);
        if sink.is_closed() {
            return Err(ErrorCode::Stale);
        }
        Ok(NotificationBindStep::Ready(NotificationPresentation {
            _sink: sink,
            item: receipt.item,
            origin,
            committed: false,
        }))
    }
}

/// Original charged notification text and its exact W2 origin. This
/// isolated fixture presents raw notification text with the existing
/// pronunciation engine, NOT production notification settings/rules
/// or legacy state-only region effects. Those remain host integration.
pub struct NotificationPresentation<'a> {
    _sink: &'a EventSink,
    item: QueuedEvent,
    origin: OutputOrigin,
    committed: bool,
}

fn notification(event: &AccessibilityEvent) -> Result<(&str, Priority), ErrorCode> {
    let (text, politeness) = match event {
        AccessibilityEvent::AppNotification {
            text, politeness, ..
        } => (text.as_str(), *politeness),
        AccessibilityEvent::LiveRegion(region) => (region.text.as_str(), region.politeness),
        _ => return Err(ErrorCode::Unsupported),
    };
    let priority = match politeness {
        Politeness::Assertive => Priority::Critical,
        Politeness::Polite => Priority::Background,
        Politeness::Off => return Err(ErrorCode::Unsupported),
    };
    Ok((text, priority))
}

impl NotificationPresentation<'_> {
    pub fn identity(&self) -> OriginIdentity {
        self.origin.identity()
    }

    /// Reserve from the existing W2 ledger, no new output queue or
    /// payload copy. Borrow of the actual manager ends on return.
    /// Dropping/Busy leaves this original presentation retryable.
    pub fn prepare<'a>(
        &'a mut self,
        port: &OutputPort,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
    ) -> Result<NotificationPreparation<'a>, ErrorCode> {
        self.prepare_with_history(port, manager, route, stage_limit, false)
    }

    /// Only for an explicitly user-opted-in ordinary notification
    /// presentation, never history viewing or private/unknown input.
    /// This isolated fixture does not change production history settings.
    pub fn prepare_history_eligible<'a>(
        &'a mut self,
        port: &OutputPort,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
    ) -> Result<NotificationPreparation<'a>, ErrorCode> {
        self.prepare_with_history(port, manager, route, stage_limit, true)
    }

    fn prepare_with_history<'a>(
        &'a mut self,
        port: &OutputPort,
        manager: &TtsManager,
        route: Route,
        stage_limit: usize,
        history_eligible: bool,
    ) -> Result<NotificationPreparation<'a>, ErrorCode> {
        if self.committed {
            return Err(ErrorCode::Stale);
        }
        let (text, priority) = notification(&self.item.event)?;
        let job = if history_eligible {
            manager.prepare_fenced_history(
                port,
                route,
                &self.origin,
                priority,
                text,
                stage_limit,
            )?
        } else {
            manager.prepare_fenced_speech(
                port,
                route,
                &self.origin,
                priority,
                text,
                &[],
                stage_limit,
            )?
        };
        Ok(NotificationPreparation {
            job,
            committed: &mut self.committed,
        })
    }
}

#[must_use = "run or drop the exact charged notification preparation"]
pub struct NotificationPreparation<'a> {
    job: FencedSpeechPreparation<'a>,
    committed: &'a mut bool,
}

impl NotificationPreparation<'_> {
    pub fn run(self) -> Result<OutputTag, ErrorCode> {
        let tag = self.job.run()?;
        *self.committed = true;
        Ok(tag)
    }
}
