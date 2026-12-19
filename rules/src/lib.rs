//! The rules of the repository. They are in `tests/`. This crate is never published.
//!
//! Its library holds one rule itself: the lints below are the lints of each adapter's library.
//! `tests/architecture.rs` checks that each adapter's `src/lib.rs` has this list.
#![warn(
    missing_docs,
    unreachable_pub,
    clippy::allow_attributes,
    clippy::dbg_macro,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::let_underscore_must_use,
    clippy::panic,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::todo,
    clippy::unimplemented,
    clippy::unwrap_used
)]
