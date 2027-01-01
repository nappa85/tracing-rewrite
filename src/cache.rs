use std::{
    collections::HashMap,
    hash::Hash,
    sync::{OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard},
};

use tracing::{field::FieldSet, Level, Metadata};
use tracing_core::Kind;

type StaticMetadata = &'static Metadata<'static>;

/// Address of the original metadata and new level
type EventKey = (usize, Level);

/// All the events of the `log` crate with the same level share a single metadata, so they're
/// told apart by their origin
#[derive(PartialEq, Eq, Hash)]
struct LogKey<'a> {
    original: usize,
    level: Level,
    target: &'a str,
    module_path: Option<&'a str>,
    file: Option<&'a str>,
    line: Option<u32>,
}

/// Rewritten metadata.
///
/// `Event` requires `&'static Metadata<'static>`, and a formatter is free to hold on to that
/// reference, so metadata must be leaked. Caching it means leaking once per origin and level,
/// instead of once per event. The cache is shared by the whole process, so that creating many
/// formatters doesn't leak more.
#[derive(Default)]
pub(crate) struct MetadataCache {
    events: RwLock<HashMap<EventKey, StaticMetadata>>,
    log_events: RwLock<HashMap<LogKey<'static>, StaticMetadata>>,
}

impl MetadataCache {
    pub(crate) fn global() -> &'static Self {
        static CACHE: OnceLock<MetadataCache> = OnceLock::new();
        CACHE.get_or_init(Self::default)
    }

    pub(crate) fn event(&self, original: StaticMetadata, level: Level) -> StaticMetadata {
        let key = (address(original), level);
        if let Some(metadata) = read(&self.events).get(&key) {
            return metadata;
        }

        write(&self.events)
            .entry(key)
            .or_insert_with(|| leak(original, original, level))
    }

    pub(crate) fn log_event(
        &self,
        original: StaticMetadata,
        normalized: &Metadata<'_>,
        level: Level,
    ) -> StaticMetadata {
        let key = LogKey {
            original: address(original),
            level,
            target: normalized.target(),
            module_path: normalized.module_path(),
            file: normalized.file(),
            line: normalized.line(),
        };
        if let Some(metadata) = find(&read(&self.log_events), &key) {
            return metadata;
        }

        let mut log_events = write(&self.log_events);
        // Another thread may have added it in the meantime
        if let Some(metadata) = find(&log_events, &key) {
            return metadata;
        }

        let origin = Metadata::new(
            original.name(),
            leak_str(normalized.target()),
            level,
            normalized.file().map(leak_str),
            normalized.line(),
            normalized.module_path().map(leak_str),
            FieldSet::new(&[], original.callsite()),
            Kind::EVENT,
        );
        let metadata = leak(original, &origin, level);
        let key = LogKey {
            target: metadata.target(),
            module_path: metadata.module_path(),
            file: metadata.file(),
            ..key
        };
        log_events.insert(key, metadata);
        metadata
    }
}

fn address(metadata: StaticMetadata) -> usize {
    metadata as *const Metadata<'static> as usize
}

fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

/// The map's keys are `'static`, but covariance allows searching with a shorter lived one
fn find<'a>(
    log_events: &HashMap<LogKey<'a>, StaticMetadata>,
    key: &LogKey<'a>,
) -> Option<StaticMetadata> {
    log_events.get(key).copied()
}

fn leak_str(s: &str) -> &'static str {
    Box::leak(s.into())
}

/// Builds metadata with the fields of `original` and the position of `origin`
fn leak(original: StaticMetadata, origin: &Metadata<'static>, level: Level) -> StaticMetadata {
    let names = original
        .fields()
        .iter()
        .map(|field| field.name())
        .collect::<Box<[&'static str]>>();

    Box::leak(Box::new(Metadata::new(
        original.name(),
        origin.target(),
        level,
        origin.file(),
        origin.line(),
        origin.module_path(),
        FieldSet::new(Box::leak(names), original.callsite()),
        Kind::EVENT,
    )))
}
