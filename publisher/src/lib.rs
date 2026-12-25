//! Gets match data from American Soccer Analysis (ASA), builds the site from it
//! as files, and publishes them.
//!
//! Each part reads only what the part before it left: [`sync`] writes
//! [`records`], [`build`] turns records into files, and [`publish`] sends the
//! files that changed. The deciding parts take values and return values. Only
//! thin code around them touches the network, disk or clock. [`pass`] runs them in
//! turn, [`backup`] copies the records once a week, and [`telemetry`] reports what it did.
//!
//! [`evaluate`] is separate: it tests the forecast models against past seasons.

pub mod asa;
pub mod backup;
pub mod build;
pub mod catalog;
pub mod disk;
pub mod evaluate;
pub mod goals;
pub mod pass;
pub mod preview;
pub mod publish;
pub mod records;
pub mod seasons;
pub mod sync;
pub mod telemetry;
