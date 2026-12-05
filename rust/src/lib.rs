//! appstore-connect-mcp library crate.
//!
//! The whole server is exposed as a library so it can be embedded (iOS static
//! library via the C ABI in `ffi.rs`, HTTP transport via `http::run_http`) as
//! well as run as the CLI binary in `main.rs`.

pub mod auth;
pub mod cli;
pub mod client;
pub mod codegen;
pub mod data;
pub mod demo;
pub mod ffi;
pub mod gplay;
pub mod http;
pub mod knowledge;
pub mod mcp;
pub mod mobile;
pub mod msstore;
pub mod pairing;
pub mod provider;
pub mod suggest;
pub mod telemetry;
pub mod tools;
pub mod types;
