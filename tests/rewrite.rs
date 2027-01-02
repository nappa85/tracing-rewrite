use std::{
    error::Error,
    fmt, io,
    sync::{Arc, Mutex},
};

use tracing::{error, error_span, subscriber::with_default, Event, Level, Metadata, Subscriber};
use tracing_rewrite::{EventFormatter, FixedEventFormatter};
use tracing_subscriber::{
    fmt::{format::Writer, FmtContext, FormatEvent, FormatFields},
    registry::LookupSpan,
};

#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl Output {
    fn take(&self) -> String {
        String::from_utf8(std::mem::take(&mut *self.0.lock().unwrap())).unwrap()
    }
}

impl io::Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn error_to_warn(metadata: &Metadata<'_>) -> Option<Level> {
    (*metadata.level() == Level::ERROR).then_some(Level::WARN)
}

/// Returns what `emit` prints without and with the wrapper, checking that both variants agree
fn text(
    check: impl Fn(&Metadata<'_>) -> Option<Level> + Clone + Send + Sync + 'static,
    emit: impl Fn(),
) -> (String, String) {
    let output = Output::default();
    let writer = output.clone();
    let builder = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(move || writer.clone());
    with_default(builder.finish(), &emit);
    let original = output.take();

    let writer = output.clone();
    let builder = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .map_event_format(|f| EventFormatter::new(f, check.clone()));
    with_default(builder.finish(), &emit);
    let rewritten = output.take();

    let writer = output.clone();
    let builder = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .map_event_format(|f| FixedEventFormatter::<32, _, _>::new(f, check));
    with_default(builder.finish(), &emit);
    assert_eq!(output.take(), rewritten);

    (original, rewritten)
}

#[derive(Debug)]
struct TestError(&'static str, Option<Box<TestError>>);

impl fmt::Display for TestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl Error for TestError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.1.as_deref().map(|e| e as _)
    }
}

#[test]
fn only_the_level_changes() {
    let (original, rewritten) = text(error_to_warn, || {
        let span = error_span!("outer", id = 1);
        let _guard = span.enter();
        let err = TestError(
            "outer error",
            Some(Box::new(TestError("inner error", None))),
        );
        error!(
            int = -42,
            uint = 42u64,
            big = u128::MAX,
            float = 1.5,
            ok = true,
            name = "bob",
            bytes = &b"raw"[..],
            empty = tracing::field::Empty,
            debug = ?Some("x"),
            display = %"y",
            err = &err as &dyn Error,
            "message {}",
            1
        );
    });

    assert!(original.contains(r#"name="bob""#), "{original}");
    assert!(original.contains("inner error"), "{original}");
    assert_eq!(rewritten, original.replacen("ERROR", " WARN", 1));
}

#[test]
fn unselected_events_are_untouched() {
    let (original, rewritten) = text(
        |metadata| (metadata.target() == "noisy").then_some(Level::WARN),
        || {
            error!(target: "noisy", "a");
            error!(target: "other", "b");
        },
    );

    assert_eq!(original, "ERROR noisy: a\nERROR other: b\n");
    assert_eq!(rewritten, " WARN noisy: a\nERROR other: b\n");
}

#[test]
fn json_keeps_types() {
    let output = Output::default();
    let writer = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .without_time()
        .with_writer(move || writer.clone())
        .map_event_format(|f| EventFormatter::new(f, error_to_warn))
        .finish();
    with_default(
        subscriber,
        || error!(target: "t", user = 42, ok = true, name = "bob", "msg"),
    );

    assert_eq!(
        output.take(),
        concat!(
            r#"{"level":"WARN","fields":{"message":"msg","user":42,"ok":true,"name":"bob"},"#,
            r#""target":"t"}"#,
            "\n"
        )
    );
}

#[test]
fn many_fields() {
    let (original, rewritten) = text(error_to_warn, || {
        error!(
            a = 1,
            b = 2,
            c = 3,
            d = 4,
            e = 5,
            f = 6,
            g = 7,
            h = 8,
            i = 9,
            j = 10,
            k = 11,
            l = 12,
            m = 13,
            n = 14,
            o = 15,
            p = 16,
            q = 17,
            r = 18,
            s = 19,
            t = 20,
            "msg"
        );
    });

    assert!(original.contains("t=20"), "{original}");
    assert_eq!(rewritten, original.replacen("ERROR", " WARN", 1));
}

#[test]
fn log_events_use_their_own_target() {
    tracing_log::LogTracer::init().unwrap();

    let (original, rewritten) = text(
        |metadata| (metadata.target() == "noisy").then_some(Level::WARN),
        || {
            log::error!(target: "noisy", "a");
            log::error!(target: "other", "b");
            log::error!(target: "noisy", "c");
        },
    );

    // Some versions of tracing-subscriber leave trailing spaces
    let lines = |s: &str| {
        s.lines()
            .map(|l| l.trim_end().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines(&original),
        ["ERROR noisy: a", "ERROR other: b", "ERROR noisy: c"]
    );
    assert_eq!(
        lines(&rewritten),
        [" WARN noisy: a", "ERROR other: b", " WARN noisy: c"]
    );
}

#[test]
fn filters_see_the_original_level() {
    let output = Output::default();
    let writer = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(Level::ERROR)
        .with_writer(move || writer.clone())
        .map_event_format(|f| EventFormatter::new(f, |_: &Metadata<'_>| Some(Level::DEBUG)))
        .finish();
    with_default(subscriber, || error!(target: "t", "msg"));

    assert_eq!(output.take(), "DEBUG t: msg\n");
}

/// What a formatter can observe about an event
#[derive(Clone, Default)]
struct Spy(Arc<Mutex<Vec<Seen>>>);

struct Seen {
    #[cfg(feature = "i_really_want_memory_leak")]
    metadata: &'static Metadata<'static>,
    is_root: bool,
    is_contextual: bool,
    has_parent: bool,
}

impl<S, N> FormatEvent<S, N> for Spy
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _: &FmtContext<'_, S, N>,
        _: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        self.0.lock().unwrap().push(Seen {
            #[cfg(feature = "i_really_want_memory_leak")]
            metadata: event.metadata(),
            is_root: event.is_root(),
            is_contextual: event.is_contextual(),
            has_parent: event.parent().is_some(),
        });
        Ok(())
    }
}

fn spy(emit: impl FnOnce()) -> Vec<Seen> {
    let spy = Spy::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(io::sink)
        .event_format(EventFormatter::new(spy.clone(), error_to_warn))
        .finish();
    with_default(subscriber, emit);
    let seen = std::mem::take(&mut *spy.0.lock().unwrap());
    seen
}

#[cfg(feature = "i_really_want_memory_leak")]
#[test]
fn leaked_metadata_outlives_the_event() {
    let seen = spy(|| error!(target: "t", "msg"));

    assert_eq!(seen[0].metadata.target(), "t");
    assert_eq!(*seen[0].metadata.level(), Level::WARN);
}

#[test]
#[should_panic(expected = "event has 3 fields, but VISITOR_SIZE is 2")]
fn too_many_fields() {
    let subscriber = tracing_subscriber::fmt()
        .with_writer(io::sink)
        .map_event_format(|f| FixedEventFormatter::<2, _, _>::new(f, error_to_warn))
        .finish();
    with_default(subscriber, || error!(a = 1, b = 2, "msg"));
}

#[test]
fn parent_is_preserved() {
    let seen = spy(|| {
        let span = error_span!("span");
        error!("contextual");
        error!(parent: None, "root");
        error!(parent: &span, "child");
    });

    let seen = seen
        .iter()
        .map(|s| (s.is_contextual, s.is_root, s.has_parent))
        .collect::<Vec<_>>();
    assert_eq!(
        seen,
        [
            (true, false, false),
            (false, true, false),
            (false, false, true)
        ]
    );
}
