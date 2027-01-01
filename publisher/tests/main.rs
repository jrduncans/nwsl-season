//! The publisher's tests, as one program. Cargo would otherwise link one for each file and
//! run them in turn, so the slow ones couldn't run beside each other. A new file runs only
//! once it is listed here.

mod common;

mod clinching;
mod evaluate;
mod forecasts;
mod layers;
mod next_season;
mod passing;
mod preview;
mod publish;
mod rebuild;
mod replay;
mod shots;
mod stages;
mod sync;
mod telemetry;
