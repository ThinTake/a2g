//! `a2g-sdk`: Native Rust SDK for the Agent-to-GUI Protocol (A2G) and AgentBus.
//!
//! Provides a type-safe asynchronous client library connecting over local IPC,
//! declarative tool derive macros (`#[derive(A2gTool)]`), reactive RFC 6902
//! JSON Patch state sync, LIFO undo stack, and a trait-based visual synchronizer.

pub mod client;
pub mod error;
pub mod events;
pub mod state;
pub mod tools;
pub mod transport;
pub mod undo;
pub mod visual;

pub use client::{A2gClient, A2gClientBuilder, WindowDispatchDelegate};
pub use error::A2gSdkError;
pub use events::EventEmitter;
pub use state::{A2gState, StateSync};
pub use tools::{
    A2gToolHandler, A2gToolMeta, FnTool, RegisteredTool, ToolExecutionContext, ToolOutput,
};
pub use undo::{UndoAction, UndoRegistry};
pub use visual::{
    A2gVisualRenderer, ConfirmDecision, DynVisualRenderer, HeadlessVisualRenderer, StepDecision,
    VisualContext,
};

/// Re-export protocol wire types for zero redefinition.
pub use a2g_protocol as protocol;

/// Re-export derive macros.
pub use a2g_sdk_macros::A2gTool;
