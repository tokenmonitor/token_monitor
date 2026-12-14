//! TokenMon's MCP server core, independent of any transport.
//!
//! Agents ask TokenMon how much quota each AI provider has left so they can
//! spread work across providers. This crate holds:
//!
//! - [`report`]: the read-only data the tools return (quota windows, state,
//!   history). It has no field that could carry a credential or an account
//!   email.
//! - [`ranking`]: the `best_provider` load-balancing hint.
//! - [`tools`]: the tool definitions and typed argument parsing.
//! - [`handler`]: the JSON-RPC 2.0 / MCP handler that turns one request body
//!   into one reply, answered from a [`handler::ReportSource`] the app
//!   implements over its pollers and stores.
//! - [`server`]: the loopback HTTP transport (bearer token, Host and Origin
//!   checks, body limits) on top of [`handler::McpHandler::handle`].

pub mod handler;
pub mod ranking;
pub mod report;
pub mod server;
pub mod tools;
