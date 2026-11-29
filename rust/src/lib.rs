//! appstore-connect-mcp library crate.
//!
//! The whole server is exposed as a library so it can be embedded (iOS static
//! library via the C ABI in `ffi.rs`, HTTP transport via `http::run_http`) as
//! well as run as the CLI binary in `main.rs`.

pub mod auth;
pub mod client;
pub mod data;
pub mod http;
pub mod knowledge;
pub mod mcp;
pub mod tools;
pub mod types;
