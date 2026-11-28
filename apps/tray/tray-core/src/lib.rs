//! AgentBus tray core: status polling, menu state, MCP config generation,
//! autostart, Studio launching, and broker supervision.
//!
//! No GUI dependency: everything here is unit-testable on any platform.
//! The `tray` binary wires this to `tray-icon`/`muda`.

pub mod autostart;
pub mod config;
pub mod ipc;
pub mod mcp_config;
pub mod paths;
pub mod platform;
pub mod status;
pub mod studio;
pub mod supervisor;
