//! Independent, lock-free keyboard interception admission.
use std::sync::atomic::{AtomicU8, Ordering};

const IDLE: u8 = 0;
const ACTIVE: u8 = 1;
const EMERGENCY: u8 = 2;

// One atomic transition ensures an emergency racing hook startup cannot be
// overwritten by ordinary activation or subsequent ordinary stop.
pub(crate) struct Interception(AtomicU8);

impl Interception {
    pub(crate) const fn new() -> Self {
        Self(AtomicU8::new(IDLE))
    }

    pub(crate) fn enable(&self) -> bool {
        self.0
            .compare_exchange(IDLE, ACTIVE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(crate) fn disable(&self) {
        let _ = self
            .0
            .compare_exchange(ACTIVE, IDLE, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(crate) fn emergency(&self) {
        self.0.store(EMERGENCY, Ordering::Release);
    }

    pub(crate) fn enabled(&self) -> bool {
        self.0.load(Ordering::Acquire) == ACTIVE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn ordinary_stop_can_rearm_but_emergency_cannot() {
        let gate = Interception::new();
        assert!(!gate.enabled());
        assert!(gate.enable());
        assert!(gate.enabled());
        gate.disable();
        assert!(!gate.enabled());
        assert!(gate.enable());
        gate.emergency();
        gate.disable();
        assert!(!gate.enabled());
        assert!(!gate.enable());
        let pending = Interception::new();
        pending.emergency();
        assert!(!pending.enable());
    }

    #[test]
    fn emergency_wins_against_concurrent_activation() {
        for _ in 0..64 {
            let gate = Arc::new(Interception::new());
            let other = Arc::clone(&gate);
            let worker = std::thread::spawn(move || other.enable());
            gate.emergency();
            assert!(worker.join().is_ok());
            assert!(!gate.enabled());
            assert!(!gate.enable());
        }
    }
}
