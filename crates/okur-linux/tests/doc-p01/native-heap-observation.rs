// Installed ONLY inside the temporary exact-pin runtime test executable.
// This is a measurement of process-wide requested Rust allocation layouts,
// not an admission mechanism, native allocator bound, or production ledger.
// System is still the allocator; no pointer tagging or content collection.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct ObservedSystem;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);

fn add(bytes: usize) {
    let after = LIVE.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK.fetch_max(after, Ordering::Relaxed);
    CALLS.fetch_add(1, Ordering::Relaxed);
}

// SAFETY: every operation delegates the exact pointer/layout to System.
// Counters neither allocate nor affect allocation success or ownership.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            add(layout.size());
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            add(layout.size());
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) };
    }
    unsafe fn realloc(&self, ptr: *mut u8, old: Layout, new: usize) -> *mut u8 {
        let result = unsafe { System.realloc(ptr, old, new) };
        if !result.is_null() {
            if new >= old.size() {
                add(new - old.size());
            } else {
                LIVE.fetch_sub(old.size() - new, Ordering::Relaxed);
                CALLS.fetch_add(1, Ordering::Relaxed);
            }
        }
        result
    }
}

#[global_allocator]
static OBSERVED_SYSTEM: ObservedSystem = ObservedSystem;

#[derive(Clone, Copy)]
pub(crate) struct Snapshot {
    pub(crate) live: usize,
    pub(crate) peak: usize,
    pub(crate) calls: usize,
}

pub(crate) fn sample() -> Snapshot {
    Snapshot {
        live: LIVE.load(Ordering::Relaxed),
        peak: PEAK.load(Ordering::Relaxed),
        calls: CALLS.load(Ordering::Relaxed),
    }
}

// Only the independently supervised single diagnostic test resets this
// high-water observation. Concurrent activity and non-atomic sampling
// remain explicit measurement limitations.
pub(crate) fn begin() -> Snapshot {
    let before = sample();
    PEAK.store(before.live, Ordering::Relaxed);
    sample()
}
