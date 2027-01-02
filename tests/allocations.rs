//! Counts the allocations needed by rewriting
#![cfg(not(feature = "i_really_want_memory_leak"))]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    io,
};

use tracing::{error, subscriber::with_default, Level, Metadata, Subscriber};
use tracing_rewrite::{EventFormatter, FixedEventFormatter};

struct Counter;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// Safety: everything is forwarded to the system allocator
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counter = Counter;

const EVENTS: usize = 100;

fn allocations(subscriber: impl Subscriber + Send + Sync + 'static) -> usize {
    let emit = || error!(user = 42, name = "bob", debug = ?Some("x"), "message {}", 1);
    with_default(subscriber, || {
        // Initializes the formatter's buffer
        emit();
        let before = ALLOCATIONS.with(Cell::get);
        for _ in 0..EVENTS {
            emit();
        }
        ALLOCATIONS.with(Cell::get) - before
    })
}

fn fixed(level: Option<Level>) -> usize {
    allocations(
        tracing_subscriber::fmt()
            .with_writer(io::sink)
            .map_event_format(|f| {
                FixedEventFormatter::<8, _, _>::new(f, move |_: &Metadata<'_>| level)
            })
            .finish(),
    )
}

fn heap(level: Option<Level>) -> usize {
    allocations(
        tracing_subscriber::fmt()
            .with_writer(io::sink)
            .map_event_format(|f| EventFormatter::new(f, move |_: &Metadata<'_>| level))
            .finish(),
    )
}

#[test]
fn fixed_does_not_allocate() {
    assert_eq!(fixed(Some(Level::WARN)), fixed(None));
}

#[test]
fn heap_allocates_once_per_rewritten_event() {
    assert_eq!(heap(Some(Level::WARN)), heap(None) + EVENTS);
}
