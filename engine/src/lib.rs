//! Season calculations for the site, compiled to one WebAssembly file.
//!
//! The Go server runs the file through wazero ([`internal/engine`]) and a
//! browser can run the same bytes. Nothing here reads a clock, a file or a
//! random source, so one request always has one answer. Forecasts make their
//! random numbers from a seed in the request.
//!
//! [`internal/engine`]: ../../internal/engine

mod abi;
pub mod clinching;
pub mod clinching_answers;
pub mod clinching_team;
mod exp;
pub mod forecast;
pub mod forecast_lab;
pub mod forecast_models;
mod hash;
pub mod league;
pub mod playoffs_forecast;
pub mod schedule_difficulty;
pub mod schedule_load;
pub mod standings;
mod web;
