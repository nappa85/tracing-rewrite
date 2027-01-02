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

## Avoiding allocations

`EventFormatter` allocates once for every rewritten event, freeing the memory right after formatting it. `FixedEventFormatter` uses the stack instead:

```rust
use tracing::{Level, Metadata};
use tracing_rewrite::FixedEventFormatter;

tracing_subscriber::fmt()
    .map_event_format(|formatter| {
        FixedEventFormatter::<16, _, _>::new(formatter, |metadata: &Metadata<'_>| {
            (*metadata.level() == Level::ERROR).then_some(Level::WARN)
        })
    })
    .init();
```

The first generic parameter, `VISITOR_SIZE`, is the maximum number of fields, message included, of the events to rewrite. Rewriting an event with more fields **panics**, so choose a size and test it in your application. Events from the `log` crate have 5 fields.

## Features

| Feature | Default | Enables |
|---|---|---|
| `tracing_std` | yes | The formatters, because `tracing_subscriber::fmt` requires `std` |
| `alloc` | yes | The variants without `VISITOR_SIZE`: `EventFormatter` and `with_level` |
| `i_really_want_memory_leak` | no | See [Limitations](#limitations) |

Without `tracing_std` the crate is `no_std`, and provides the functions the formatters are based on, to be used inside your own `Subscriber` or `Layer`: `with_level_fixed` and, with the `alloc` feature, `with_level`.

## Limitations

- Only the **formatted output** is rewritten. Filters (e.g. `EnvFilter`) and other layers (e.g. OpenTelemetry or Sentry) still see the original level, so this crate helps when your alarms are based on the formatted logs.
- The decision is based on the event's metadata, not on its message or fields.
- `tracing` wants metadata to be `'static`, but the rewritten one only lives while the event is being formatted. A formatter that stores `event.metadata()`, or anything borrowed from it, for later use would cause undefined behaviour. That is possible, but unlikely: the formatters in `tracing-subscriber` don't. If yours does, enable the `i_really_want_memory_leak` feature, that leaks the metadata of every rewritten event.

## Upgrading from 0.2

- Rewritten metadata is no longer cached forever, see [Limitations](#limitations) for what this requires from the wrapped formatter.
- If you disabled the default features, enable `tracing_std` and `alloc` to keep using `EventFormatter`.

## Upgrading from 0.1

- `EventFormatter::<10, _, _>::new` becomes `EventFormatter::new`, or `FixedEventFormatter::<10, _, _>::new` to keep choosing the size.
- The function receives `&Metadata<'_>` instead of `&Metadata<'static>`.
- `VISITOR_SIZE` now counts all the fields declared by the event, including the ones without a value.
