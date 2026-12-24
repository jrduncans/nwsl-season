//! The WebAssembly interface.
//!
//! A host writes a JSON request into memory from [`alloc`], calls a
//! calculation, and reads the JSON response, whose address is the high half of
//! the returned number and length the low half. A response is `{"ok": …}` or
//! `{"error": "…"}`; an error means the request was invalid.
//!
//! A host uses a new instance for each call and then drops it, which frees all
//! of its memory. That also makes a trap harmless: a panic, a full memory or a
//! stack overflow ends that instance only.
//!
//! The exports are the only code allowed `unsafe`, and only for `no_mangle`: it
//! gives an export the name that hosts call it by, and Rust can't check that no
//! other library uses the same name.

use std::cell::RefCell;

use serde::{Serialize, de::DeserializeOwned};

use crate::{clinching_team, forecast_lab, playoffs_forecast};

thread_local! {
    /// The request that the next calculation answers.
    static REQUEST: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Reserves `len` bytes for a request.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    REQUEST.with_borrow_mut(|request| {
        *request = vec![0; len];
        request.as_mut_ptr()
    })
}

/// One team's clinching page contents as HTML.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn clinching_team() -> u64 {
    answer(&REQUEST.take(), clinching_team::draw)
}

/// Forecast Lab's forecast as HTML.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn forecast_lab() -> u64 {
    answer(&REQUEST.take(), forecast_lab::draw)
}

/// Playoffs Forecast Lab's forecast as HTML.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn playoffs_forecast() -> u64 {
    answer(&REQUEST.take(), playoffs_forecast::draw)
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Response<T> {
    Ok(T),
    Error(String),
}

fn answer<Q: DeserializeOwned, A: Serialize>(
    request: &[u8],
    calculate: impl Fn(&Q) -> Result<A, String>,
) -> u64 {
    let response = match serde_json::from_slice(request) {
        Ok(request) => calculate(&request).map_or_else(Response::Error, Response::Ok),
        Err(error) => Response::Error(error.to_string()),
    };
    hand_over(serde_json::to_vec(&response).expect("a response has only string keys"))
}

fn hand_over(bytes: Vec<u8>) -> u64 {
    let len = bytes.len() as u64;
    let address = Box::into_raw(bytes.into_boxed_slice()).cast::<u8>() as usize as u64;
    address << 32 | len
}
