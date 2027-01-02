#![cfg_attr(all(feature = "tracing_std", feature = "alloc"), doc = include_str!("../README.md"))]
#![cfg_attr(
    not(all(feature = "tracing_std", feature = "alloc")),
    doc = "Conditional rewriting of the level of tracing logs"
)]
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

#[cfg(any(feature = "alloc", feature = "i_really_want_memory_leak"))]
extern crate alloc;
#[cfg(feature = "tracing_std")]
extern crate std;

#[cfg(feature = "tracing_std")]
mod formatter;
mod rewrite;
mod visitor;

#[cfg(all(feature = "tracing_std", feature = "alloc"))]
pub use formatter::EventFormatter;
#[cfg(feature = "tracing_std")]
pub use formatter::FixedEventFormatter;
#[cfg(feature = "alloc")]
pub use rewrite::with_level;
pub use rewrite::with_level_fixed;
