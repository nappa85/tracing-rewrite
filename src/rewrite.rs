use tracing::{field::FieldSet, Event, Level, Metadata};
use tracing_core::Kind;

#[cfg(feature = "alloc")]
use crate::visitor::Heap;
use crate::visitor::{Fixed, Storage};

#[cfg(feature = "alloc")]
/// Calls `f` with a copy of `event` having a different level, allocating once to store its values.
///
/// ```
/// use tracing::{Event, Level};
///
/// fn on_event(event: &Event<'_>) {
///     // Safety: the closure doesn't keep references to the metadata
///     unsafe {
///         tracing_rewrite::with_level(event, Level::WARN, |event| {
///             assert_eq!(*event.metadata().level(), Level::WARN);
///         })
///     }
/// }
/// ```
///
/// # Safety
///
/// The metadata of the new event is `'static` only according to its type: `f` must not let
/// [`Event::metadata`], or anything borrowed from it, outlive the call. This doesn't apply when
/// the `i_really_want_memory_leak` feature is enabled.
pub unsafe fn with_level<R>(event: &Event<'_>, level: Level, f: impl FnOnce(&Event<'_>) -> R) -> R {
    // Safety: same requirements
    unsafe { rewrite::<Heap, R>(event, None, level, f) }
}

/// Calls `f` with a copy of `event` having a different level, without allocating.
///
/// ```
/// use tracing::{Event, Level};
///
/// fn on_event(event: &Event<'_>) {
///     // Safety: the closure doesn't keep references to the metadata
///     unsafe {
///         tracing_rewrite::with_level_fixed::<16, _>(event, Level::WARN, |event| {
///             assert_eq!(*event.metadata().level(), Level::WARN);
///         })
///     }
/// }
/// ```
///
/// # Safety
///
/// The metadata of the new event is `'static` only according to its type: `f` must not let
/// [`Event::metadata`], or anything borrowed from it, outlive the call. This doesn't apply when
/// the `i_really_want_memory_leak` feature is enabled.
///
/// # Panics
///
/// Panics if the event has more than `VISITOR_SIZE` fields, message included.
pub unsafe fn with_level_fixed<const VISITOR_SIZE: usize, R>(
    event: &Event<'_>,
    level: Level,
    f: impl FnOnce(&Event<'_>) -> R,
) -> R {
    // Safety: same requirements
    unsafe { rewrite::<Fixed<VISITOR_SIZE>, R>(event, None, level, f) }
}

/// Same as [`with_level_fixed`], optionally replacing the position of the event with the one of `origin`
///
/// # Safety
///
/// Same as [`with_level_fixed`]
pub(crate) unsafe fn rewrite<V: Storage, R>(
    event: &Event<'_>,
    origin: Option<&Metadata<'_>>,
    level: Level,
    f: impl FnOnce(&Event<'_>) -> R,
) -> R {
    let original = event.metadata();

    // Safety: FieldSet isn't Clone, but it only contains shared `'static` references
    // ```rust
    // pub struct FieldSet {
    //     names: &'static [&'static str],
    //     callsite: callsite::Identifier, // wraps a &'static dyn Callsite
    // }
    // ```
    // and doesn't implement Drop, so it can be copied
    let fields: FieldSet = unsafe { core::ptr::read(original.fields()) };

    #[cfg(feature = "i_really_want_memory_leak")]
    let metadata = {
        use alloc::boxed::Box;

        let leak = |s: &str| -> &'static str { Box::leak(s.into()) };
        let (target, file, line, module_path) = match origin {
            Some(origin) => (
                leak(origin.target()),
                origin.file().map(leak),
                origin.line(),
                origin.module_path().map(leak),
            ),
            None => (
                original.target(),
                original.file(),
                original.line(),
                original.module_path(),
            ),
        };
        &*Box::leak(Box::new(Metadata::new(
            original.name(),
            target,
            level,
            file,
            line,
            module_path,
            fields,
            Kind::EVENT,
        )))
    };

    #[cfg(not(feature = "i_really_want_memory_leak"))]
    let origin = origin.unwrap_or(original);
    #[cfg(not(feature = "i_really_want_memory_leak"))]
    let metadata = Metadata::new(
        original.name(),
        origin.target(),
        level,
        origin.file(),
        origin.line(),
        origin.module_path(),
        fields,
        Kind::EVENT,
    );
    // Safety: `metadata` lives until the end of this function, and the caller guarantees that `f`
    // doesn't keep references to it
    #[cfg(not(feature = "i_really_want_memory_leak"))]
    let metadata = unsafe { &*(&metadata as *const Metadata<'_>).cast::<Metadata<'static>>() };

    V::with_values(event, |values| {
        let values = metadata.fields().value_set_all(values);
        let event = if event.is_contextual() {
            Event::new(metadata, &values)
        } else {
            // No parent here means the event is explicitly a root
            Event::new_child_of(event.parent().cloned(), metadata, &values)
        };
        f(&event)
    })
}
