//! Machine: flat (total), CSP / partial, hierarchical, orthogonal, alphabetised parallel,
//! hiding and internal events, partial + inter-proc, timers, automatic (ε).
//!
//! Std-only teaching port of `fsm-patterns`.
//!
//! Pure steps declare. Boundaries apply. Copy a vignette into a product;
//! do not wrap these modules in a machine framework.
//!
//! See the package README and `docs/` for the teaching guides
//! (glossary, authoring, timers, in-process vs inter-proc, origins)
//! and for the test, demo, and export commands.

#![forbid(unsafe_code)]

pub mod automatic;
pub mod bag;
pub mod boundary;
pub mod connection;
pub mod demo_run;
pub mod dispatch;
pub mod door;
pub mod effect;
pub mod export_doc;
pub mod file_protocol;
pub mod handoff;
pub mod hierarchy;
pub mod log;
pub mod player;
pub mod timer;
pub mod traffic;

pub use demo_run::demo_text;
pub use export_doc::export_all_document;

// `cargo test <name> -- --exact` matches these bare names. The checks live beside the exporter.
#[cfg(test)]
#[test]
fn export_rows_match_the_kotlin_oracle() {
    export_doc::tests::export_rows_match_the_kotlin_oracle();
}

#[cfg(test)]
#[test]
fn committed_export_matches_the_function() {
    export_doc::tests::committed_export_matches_the_function();
}
