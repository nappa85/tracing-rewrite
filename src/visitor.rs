use core::fmt;

use tracing::{
    field::{debug, Field, Visit},
    Event, Value,
};

type Callback<'a> = dyn FnMut(Option<&Node<'_>>) + 'a;

/// Where to store the values of an event
pub(crate) trait Storage {
    /// Calls `f` with the values of `event`, in the order of its fields.
    ///
    /// Values are only borrowed for the duration of the visitor's methods, so, to have all of them
    /// at the same time without copying, every field is visited from inside the visit of the
    /// previous one.
    fn with_values<R>(event: &Event<'_>, f: impl FnOnce(&[Option<&dyn Value>]) -> R) -> R;
}

/// Stores the values on the stack, panics if there are more than `N` fields
pub(crate) struct Fixed<const N: usize>;

impl<const N: usize> Storage for Fixed<N> {
    fn with_values<R>(event: &Event<'_>, f: impl FnOnce(&[Option<&dyn Value>]) -> R) -> R {
        let len = event.metadata().fields().len();
        assert!(
            len <= N,
            "event has {len} fields, but VISITOR_SIZE is {N}: {:?}",
            event.metadata()
        );

        visit_all(event, |last| {
            let mut values = [None; N];
            fill(&mut values, last);
            f(&values[..len])
        })
    }
}

/// Stores the values on the heap
#[cfg(feature = "alloc")]
pub(crate) struct Heap;

#[cfg(feature = "alloc")]
impl Storage for Heap {
    fn with_values<R>(event: &Event<'_>, f: impl FnOnce(&[Option<&dyn Value>]) -> R) -> R {
        visit_all(event, |last| {
            let mut values = alloc::vec![None; event.metadata().fields().len()];
            fill(&mut values, last);
            f(&values)
        })
    }
}

fn fill<'a>(values: &mut [Option<&'a dyn Value>], last: Option<&Node<'a>>) {
    let mut node = last;
    while let Some(Node {
        index,
        value,
        previous,
    }) = node
    {
        values[*index] = Some(*value);
        node = *previous;
    }
}

/// Calls `f` from inside the visit of all the fields, with the last one having a value
fn visit_all<R>(event: &Event<'_>, f: impl FnOnce(Option<&Node<'_>>) -> R) -> R {
    let mut f = Some(f);
    let mut res = None;
    visit(event, 0, None, &mut |last| {
        if let Some(f) = f.take() {
            res = Some(f(last));
        }
    });
    res.expect("the callback is always called after the last field")
}

/// Value of an already visited field, living on the stack of its visit
struct Node<'a> {
    index: usize,
    value: &'a dyn Value,
    previous: Option<&'a Node<'a>>,
}

fn visit(event: &Event<'_>, index: usize, last: Option<&Node<'_>>, f: &mut Callback<'_>) {
    if index == event.metadata().fields().len() {
        return f(last);
    }

    let mut visitor = Visitor {
        event,
        index,
        last,
        f,
        found: false,
    };
    event.record(&mut visitor);
    if !visitor.found {
        // The field has no value
        visit(event, index + 1, last, visitor.f);
    }
}

/// Looks for the field at `index`, then goes on with the next one
struct Visitor<'a, 'f> {
    event: &'a Event<'a>,
    index: usize,
    last: Option<&'a Node<'a>>,
    f: &'a mut Callback<'f>,
    found: bool,
}

impl Visitor<'_, '_> {
    fn record(&mut self, field: &Field, value: &dyn Value) {
        if self.found || field.index() != self.index {
            return;
        }

        self.found = true;
        let node = Node {
            index: self.index,
            value,
            previous: self.last,
        };
        visit(self.event, self.index + 1, Some(&node), self.f);
    }
}

impl Visit for Visitor<'_, '_> {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.record(field, &debug(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.record(field, &value);
    }

    fn record_bytes(&mut self, field: &Field, value: &[u8]) {
        self.record(field, &value);
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.record(field, &value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.record(field, &value);
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.record(field, &value);
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        self.record(field, &value);
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        self.record(field, &value);
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.record(field, &value);
    }

    #[cfg(feature = "tracing_std")]
    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.record(field, &value);
    }
}
