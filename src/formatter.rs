use std::fmt;

use tracing::{Event, Level, Metadata, Subscriber};
use tracing_log::NormalizeEvent;
use tracing_subscriber::{
    fmt::{format::Writer, FmtContext, FormatEvent, FormatFields},
    registry::LookupSpan,
};

#[cfg(feature = "alloc")]
use crate::visitor::Heap;
use crate::{
    rewrite::rewrite,
    visitor::{Fixed, Storage},
};

#[cfg(feature = "alloc")]
/// Wraps another [`FormatEvent`], changing the level of the events selected by a check function.
///
/// The check receives the event's [`Metadata`] and returns the level the event must be formatted
/// with, or `None` to leave it untouched. Events emitted through the `log` crate are checked
/// using their original target, file, line and module path.
///
/// Only the formatted output is affected: filters and other layers still see the original level.
///
/// The wrapped formatter must not keep references to the metadata of the event after returning,
/// unless the `i_really_want_memory_leak` feature is enabled.
pub struct EventFormatter<F, T> {
    formatter: F,
    check: T,
}

#[cfg(feature = "alloc")]
impl<F, T> EventFormatter<F, T>
where
    T: Fn(&Metadata<'_>) -> Option<Level> + Send + Sync,
{
    /// Wraps `formatter`, using `check` to choose the level of every event.
    pub fn new(formatter: F, check: T) -> Self {
        Self { formatter, check }
    }
}

#[cfg(feature = "alloc")]
impl<F, T, S, N> FormatEvent<S, N> for EventFormatter<F, T>
where
    F: FormatEvent<S, N>,
    T: Fn(&Metadata<'_>) -> Option<Level> + Send + Sync,
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        format::<Heap>(event, &self.check, |event| {
            self.formatter.format_event(ctx, writer, event)
        })
    }
}

/// Same as `EventFormatter`, but doesn't allocate: the values of the event are stored
/// on the stack, in an array of `VISITOR_SIZE` elements.
///
/// Wraps another [`FormatEvent`], changing the level of the events selected by a check function.
///
/// The check receives the event's [`Metadata`] and returns the level the event must be formatted
/// with, or `None` to leave it untouched. Events emitted through the `log` crate are checked
/// using their original target, file, line and module path.
///
/// Only the formatted output is affected: filters and other layers still see the original level.
///
/// The wrapped formatter must not keep references to the metadata of the event after returning,
/// unless the `i_really_want_memory_leak` feature is enabled.
///
/// # Panics
///
/// Formatting panics if an event to be rewritten has more than `VISITOR_SIZE` fields, message
/// included.
pub struct FixedEventFormatter<const VISITOR_SIZE: usize, F, T> {
    formatter: F,
    check: T,
}

impl<const VISITOR_SIZE: usize, F, T> FixedEventFormatter<VISITOR_SIZE, F, T>
where
    T: Fn(&Metadata<'_>) -> Option<Level> + Send + Sync,
{
    /// Wraps `formatter`, using `check` to choose the level of every event.
    pub fn new(formatter: F, check: T) -> Self {
        Self { formatter, check }
    }
}

impl<const VISITOR_SIZE: usize, F, T, S, N> FormatEvent<S, N>
    for FixedEventFormatter<VISITOR_SIZE, F, T>
where
    F: FormatEvent<S, N>,
    T: Fn(&Metadata<'_>) -> Option<Level> + Send + Sync,
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        format::<Fixed<VISITOR_SIZE>>(event, &self.check, |event| {
            self.formatter.format_event(ctx, writer, event)
        })
    }
}

fn format<V: Storage>(
    event: &Event<'_>,
    check: impl Fn(&Metadata<'_>) -> Option<Level>,
    f: impl FnOnce(&Event<'_>) -> fmt::Result,
) -> fmt::Result {
    // Only present for events coming from the `log` crate
    let normalized = event.normalized_metadata();

    match check(normalized.as_ref().unwrap_or(event.metadata())) {
        Some(level) if level != *event.metadata().level() => {
            // Safety: nothing guarantees that the formatter isn't keeping references to the
            // metadata, this is a documented requirement of the public types
            unsafe { rewrite::<V, _>(event, normalized.as_ref(), level, f) }
        }
        _ => f(event),
    }
}
