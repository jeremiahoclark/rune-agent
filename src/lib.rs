//! Discover and operate the public controls of an app that enables this bridge.
//!
//! A [`Host`] declares the public projection, approves each action, and dispatches
//! through its UI handlers. With the default `rune-runtime` feature,
//! `RuneHost` reads Rune's accessibility tree and invokes Rune's semantic actions.

#![forbid(unsafe_code)]

mod model;
mod service;

#[cfg(feature = "rune-runtime")]
mod runtime;

pub use model::{
    ActReport, ActRequest, Action, ActionKind, ActionStep, Checked, Control, Error, MAX_CONTROLS,
    MAX_ID_BYTES, MAX_INPUT_BYTES, MAX_LABEL_BYTES, MAX_STEPS, Revision, Role, Selector, Snapshot,
    StepFailure,
};
pub use service::{Host, Projection, ResolvedStep, act, query, snapshot};

#[cfg(feature = "rune-runtime")]
pub use runtime::{RuneControl, RuneHost};
