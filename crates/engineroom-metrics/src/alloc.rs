//! Counting global allocator for harness binaries.
//!
//! Install it only in a test or harness binary:
//!
//! ```ignore
//! #[global_allocator]
//! static ALLOC: engineroom_metrics::alloc::CountingAlloc = engineroom_metrics::alloc::CountingAlloc;
//! ```
//!
//! Allocation counts and bytes are kept per thread, so a measurement sees only
//! the work of the thread that runs it. Live and peak bytes are process-wide:
//! memory freed on another thread is still memory, and a frame's peak includes
//! whatever the process already holds.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Allocations requested by one thread since it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// `alloc`, `alloc_zeroed` and `realloc` calls.
    pub allocs: u64,
    /// Bytes requested by those calls (a `realloc` counts its new size).
    pub bytes: u64,
}

impl Counts {
    #[must_use]
    pub fn since(self, earlier: Self) -> Self {
        Self {
            allocs: self.allocs - earlier.allocs,
            bytes: self.bytes - earlier.bytes,
        }
    }
}

thread_local! {
    // Const-initialized and without `Drop`: reading it never allocates and
    // never registers a destructor, so the allocator may touch it freely.
    static THREAD: Cell<Counts> = const { Cell::new(Counts { allocs: 0, bytes: 0 }) };
}

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// [`System`] plus counters. See the module documentation.
pub struct CountingAlloc;

fn record(size: usize) {
    let _ = THREAD.try_with(|cell| {
        let mut counts = cell.get();
        counts.allocs += 1;
        counts.bytes += size as u64;
        cell.set(counts);
    });
}

fn grow(size: usize) {
    let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
    PEAK.fetch_max(live, Ordering::Relaxed);
}

fn shrink(size: usize) {
    LIVE.fetch_sub(size, Ordering::Relaxed);
}

// SAFETY: every call forwards to `System` with the caller's layout; the
// counters never touch the returned memory.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record(layout.size());
            grow(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            record(layout.size());
            grow(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded unchanged.
        unsafe { System.dealloc(ptr, layout) };
        shrink(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forwarded unchanged.
        let next = unsafe { System.realloc(ptr, layout, new_size) };
        if !next.is_null() {
            record(new_size);
            if new_size >= layout.size() {
                grow(new_size - layout.size());
            } else {
                shrink(layout.size() - new_size);
            }
        }
        next
    }
}

/// This thread's counters so far.
#[must_use]
pub fn thread_counts() -> Counts {
    THREAD.try_with(Cell::get).unwrap_or_default()
}

/// Process-wide bytes currently allocated through [`CountingAlloc`].
#[must_use]
pub fn live_bytes() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// Highest [`live_bytes`] since the last [`reset_peak`].
#[must_use]
pub fn peak_bytes() -> usize {
    PEAK.load(Ordering::Relaxed)
}

/// Starts a new peak window at the current live size.
pub fn reset_peak() {
    PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
}

/// Whether this binary routes allocations through [`CountingAlloc`].
#[must_use]
pub fn installed() -> bool {
    let before = thread_counts();
    let probe = std::hint::black_box(Box::new(0_u64));
    drop(probe);
    thread_counts().allocs > before.allocs
}
