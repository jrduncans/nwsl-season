//! Names for contents, from what they are.

use std::fmt::Write;

use sha2::{Digest, Sha256};

/// Names contents by what they are.
pub fn fingerprint(body: &[u8]) -> String {
    hex(&Sha256::digest(body)[..6])
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}
