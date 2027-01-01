use std::{error::Error, fmt};

use tracing::{
    field::{DebugValue, Field, Visit},
    Value,
};

/// Text already formatted with `Debug`, to be printed as is
pub(crate) struct Preformatted(String);

impl fmt::Debug for Preformatted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Copy of an error, preserving messages and sources
#[derive(Debug)]
struct OwnedError {
    message: String,
    source: Option<Box<OwnedError>>,
}

impl OwnedError {
    fn new(error: &(dyn Error + 'static)) -> Self {
        Self {
            message: error.to_string(),
            source: error.source().map(|source| Box::new(Self::new(source))),
        }
    }
}

impl fmt::Display for OwnedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for OwnedError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source.as_deref().map(|source| source as _)
    }
}

/// Copy of a field value, preserving its type
pub(crate) enum OwnedValue {
    Debug(DebugValue<Preformatted>),
    Str(String),
    Bool(bool),
    I64(i64),
    U64(u64),
    I128(i128),
    U128(u128),
    F64(f64),
    Error(Box<dyn Error + 'static>),
}

impl OwnedValue {
    pub(crate) fn as_value(&self) -> &dyn Value {
        match self {
            Self::Debug(value) => value,
            Self::Str(value) => value,
            Self::Bool(value) => value,
            Self::I64(value) => value,
            Self::U64(value) => value,
            Self::I128(value) => value,
            Self::U128(value) => value,
            Self::F64(value) => value,
            Self::Error(value) => value,
        }
    }
}

/// Collects the values of an event, in the order of its fields
pub(crate) struct Recorder(Vec<Option<OwnedValue>>);

impl Recorder {
    pub(crate) fn new(len: usize) -> Self {
        Self((0..len).map(|_| None).collect())
    }

    pub(crate) fn values(&self) -> &[Option<OwnedValue>] {
        &self.0
    }

    fn set(&mut self, field: &Field, value: OwnedValue) {
        if let Some(slot) = self.0.get_mut(field.index()) {
            *slot = Some(value);
        }
    }
}

impl Visit for Recorder {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let value = tracing::field::debug(Preformatted(format!("{value:?}")));
        self.set(field, OwnedValue::Debug(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.set(field, OwnedValue::Str(value.to_owned()));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.set(field, OwnedValue::Bool(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.set(field, OwnedValue::I64(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.set(field, OwnedValue::U64(value));
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        self.set(field, OwnedValue::I128(value));
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        self.set(field, OwnedValue::U128(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.set(field, OwnedValue::F64(value));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn Error + 'static)) {
        self.set(field, OwnedValue::Error(Box::new(OwnedError::new(value))));
    }
}
