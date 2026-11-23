//! `studio-core`: presentation logic for AgentBus Studio with no GPU dependency.
//!
//! The Rune shell (`studio` crate) renders these types; unit tests, the
//! headless `--tree` dump, and the form matrix all run against this crate so
//! `cargo test -p studio-core` stays fast. Wire types are imported from
//! `a2g-protocol` and never redefined here.

pub mod audit;
pub mod framing;
pub mod headless;
pub mod ipc;
pub mod messages;
pub mod payloads;
pub mod scenes;
pub mod schema_form;
pub mod state;

pub use messages::{ConnectionState, StudioCmd, StudioMsg};
pub use state::StudioState;
