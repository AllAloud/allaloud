//! Requests from the existing shared text-feedback engine. No AX objects cross threads.
use okur_core::{actions::ApplicationActions, event::TextContext, AomNode};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::SyncSender,
    Arc,
};
use std::time::Instant;

pub struct CaretRequest {
    pub epoch: u64,
    pub before: Option<TextContext>,
    pub requested: Instant,
}
pub struct MacActions {
    pub requests: SyncSender<CaretRequest>,
    pub epoch: Arc<AtomicU64>,
    pub window: Arc<crate::window::WindowRequests>,
}
impl ApplicationActions for MacActions {
    fn focus(&self, _node: &AomNode) -> bool {
        false
    }
    fn activate(&self, _node: &AomNode) -> bool {
        false
    }
    fn read_window_controls(&self) -> bool {
        self.window.request()
    }
    fn read_at_caret(&self, before: Option<&TextContext>, in_page: bool) -> bool {
        let epoch = self.epoch.load(Ordering::Acquire);
        if in_page || epoch == 0 {
            return false;
        }
        self.requests
            .try_send(CaretRequest {
                epoch,
                before: before.cloned(),
                requested: Instant::now(),
            })
            .is_ok()
    }
}
