# tracing-rewrite

This crate introduces a wrapper that allows conditional rewriting of the level of tracing logs

## Use case

Let's say you are using a third party crate that emits way too many `ERROR` logs, you don't want to suppress them because, well, suppressing errors is never a good idea, but maybe you have your own retry mechanism and your telemetry system is configured to raise an alarm with any error or with 10 warnings in a 5 minutes window.

## Usage

Wrap the event formatter with `EventFormatter`, giving it a function that returns the new level, or `None` to leave the event as it is:

```rust
use tracing::{Level, Metadata};
use tracing_rewrite::EventFormatter;

tracing_subscriber::fmt()
    .map_event_format(|formatter| {
        EventFormatter::new(formatter, |metadata: &Metadata<'_>| {
            (metadata.target().starts_with("noisy_crate") && *metadata.level() == Level::ERROR)
                .then_some(Level::WARN)
        })
    })
    .init();

// printed as WARN
tracing::error!(target: "noisy_crate::client", attempt = 1, "connection reset");
// still printed as ERROR
tracing::error!("something serious");
```

It works with any formatter, including `.json()`, and field values keep their type.

Crates using `log` instead of `tracing` are supported too: the function receives the target, file, line and module path of the original log.

## Limitations

- Only the **formatted output** is rewritten. Filters (e.g. `EnvFilter`) and other layers (e.g. OpenTelemetry or Sentry) still see the original level, so this crate helps when your alarms are based on the formatted logs.
- The decision is based on the event's metadata, not on its message or fields.
- Rewritten metadata is never freed, because `tracing` requires it to be `'static`. It's created only once for every rewritten log statement and level, so memory usage is bounded, unless a `log` user generates its targets dynamically.

## Upgrading from 0.1

- `EventFormatter` no longer has the `VISITOR_SIZE` parameter: replace `EventFormatter::<10, _, _>::new` with `EventFormatter::new`. There is no limit on the number of fields.
- The function receives `&Metadata<'_>` instead of `&Metadata<'static>`.
- The `i_really_want_memory_leak` feature has been removed, as there is no more `unsafe` code.
