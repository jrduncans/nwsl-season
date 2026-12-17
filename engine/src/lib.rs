//! Season calculations for the site, compiled to one WebAssembly file.
//!
//! The Go server runs the file through wazero ([`internal/engine`]) and a
//! browser can run the same bytes. Nothing here reads a clock, a file or a
//! random source, so one request always has one answer.
//!
//! [`internal/engine`]: ../../internal/engine

mod abi;
pub mod clinching;
