//! Shared helpers of the `soos-brand-reveal` contract tests: a per-thread allocation counter (the
//! "no allocation per frame" rule of `Docs/UI_MOTION.md` 12.1 and matrix BRV3) and float checks.

#![allow(
    dead_code,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// Allocations made by this thread (const-initialised: reading it never allocates).
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

/// Counts every allocation and reallocation of the calling thread, then forwards to `System`.
struct CountingAllocator;

// SAFETY: every method forwards to `System` with the caller's arguments unchanged, so the
// `GlobalAlloc` contract is the one of `System`; the counter is a const-initialised thread-local
// `Cell` without a destructor, so touching it never allocates or re-enters the allocator.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|c| c.set(c.get().wrapping_add(1)));
        // SAFETY: forwarded unchanged; the caller upholds `GlobalAlloc::alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|c| c.set(c.get().wrapping_add(1)));
        // SAFETY: forwarded unchanged; the caller upholds `GlobalAlloc::alloc_zeroed`'s contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|c| c.set(c.get().wrapping_add(1)));
        // SAFETY: forwarded unchanged; the caller upholds `GlobalAlloc::realloc`'s contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded unchanged; the caller upholds `GlobalAlloc::dealloc`'s contract.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// Allocations made so far by the calling thread.
pub fn allocations() -> usize {
    ALLOCATIONS.with(Cell::get)
}

/// Runs `f` and returns how many allocations the calling thread made inside it.
pub fn count_allocations(f: impl FnOnce()) -> usize {
    let before = allocations();
    f();
    allocations().wrapping_sub(before)
}

/// Asserts `|actual − expected| <= tol`, naming `what`.
#[track_caller]
pub fn close(actual: f32, expected: f32, tol: f32, what: &str) {
    assert!(
        actual.is_finite() && (actual - expected).abs() <= tol,
        "{what}: got {actual}, expected {expected} ± {tol}"
    );
}

/// Asserts two points are within `tol` of each other.
#[track_caller]
pub fn close_pt(actual: [f32; 2], expected: [f32; 2], tol: f32, what: &str) {
    let d = ((actual[0] - expected[0]).powi(2) + (actual[1] - expected[1]).powi(2)).sqrt();
    assert!(
        d.is_finite() && d <= tol,
        "{what}: got {actual:?}, expected {expected:?} ± {tol}"
    );
}
