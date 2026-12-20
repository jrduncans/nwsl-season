//! Gets match data from American Soccer Analysis (ASA), builds the site from it
//! as files, and publishes them.
//!
//! Each part reads only what the part before it left: [`sync`] writes
//! [`records`], [`build`] turns records into files, and [`publish`] sends the
//! files that changed. The deciding parts take values and return values. Only
//! thin code around them touches the network, disk or clock.

pub mod asa;
pub mod build;
pub mod catalog;
pub mod check;
mod disk;
pub mod preview;
pub mod publish;
pub mod records;
pub mod sync;
