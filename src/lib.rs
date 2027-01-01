#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod cache;
mod value;

use std::fmt;

use tracing::{field::Value, Event, Level, Metadata, Subscriber};
use tracing_log::NormalizeEvent;
use tracing_subscriber::{
    fmt::{format::Writer, FmtContext, FormatEvent, FormatFields},
    registry::LookupSpan,
};

use crate::{
    cache::MetadataCache,
    value::{OwnedValue, Recorder},
};

/// Wraps another [`FormatEvent`], changing the level of the events selected by a check function.
///
/// The check receives the event's [`Metadata`] and returns the level the event must be formatted
/// with, or `None` to leave it untouched. Events emitted through the `log` crate are checked
/// using their original target, file, line and module path.
///
/// Only the formatted output is affected: filters and other layers still see the original level.
pub struct EventFormatter<F, T> {
    formatter: F,
    check: T,
}

impl<F, T> EventFormatter<F, T>
where
    T: Fn(&Metadata<'_>) -> Option<Level> + Send + Sync,
{
    /// Wraps `formatter`, using `check` to choose the level of every event.
    pub fn new(formatter: F, check: T) -> Self {
        Self { formatter, check }
    }
}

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
        let original = event.metadata();
        // Only present for events coming from the `log` crate
        let normalized = event.normalized_metadata();

        let level = match (self.check)(normalized.as_ref().unwrap_or(original)) {
            Some(level) if level != *original.level() => level,
            _ => return self.formatter.format_event(ctx, writer, event),
        };

        let cache = MetadataCache::global();
        let metadata = match &normalized {
            Some(normalized) => cache.log_event(original, normalized, level),
            None => cache.event(original, level),
        };

        let mut recorder = Recorder::new(metadata.fields().len());
        event.record(&mut recorder);
        let values = recorder
            .values()
            .iter()
            .map(|value| value.as_ref().map(OwnedValue::as_value))
            .collect::<Vec<Option<&dyn Value>>>();
        let values = metadata.fields().value_set_all(&values);

        let event = if event.is_contextual() {
            Event::new(metadata, &values)
        } else {
            // No parent here means the event is explicitly a root
            Event::new_child_of(event.parent().cloned(), metadata, &values)
        };

        self.formatter.format_event(ctx, writer, &event)
    }
}
