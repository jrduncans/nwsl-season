//! Season calculations for the site, compiled to one WebAssembly file.
//!
//! `nwsl-publisher` calls this crate as it is, and browsers run the WebAssembly
//! file. Nothing here reads a clock, a file or a
//! random source, so one request always has one answer. Forecasts make their
//! random numbers from a seed in the request.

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
mod small_sort;
pub mod standings;
mod web;

pub use web::{chance, thousands};
