//! The WebAssembly interface.
//!
//! A host writes a JSON request into memory from [`alloc`], calls a
//! calculation with its address and length, and reads the JSON response, whose
//! address is the high half of the returned number and length the low half.
//! A response is `{"ok": …}` or `{"error": "…"}`; an error means the request
//! was invalid.
//!
//! A host uses a new instance for each call and then drops it, which frees all
//! of its memory. That also makes a trap harmless: a panic, a full memory or a
//! stack overflow ends that instance only. After a panic [`panic_message`]
//! says what it was.

#![allow(unsafe_code)]

use std::sync::{Mutex, Once};

use serde::{Serialize, de::DeserializeOwned};

use crate::{
    clinching, clinching_answers, clinching_team, forecast, forecast_lab, playoffs_forecast,
};

static PANIC: Mutex<String> = Mutex::new(String::new());

/// Reserves `len` bytes for a request.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            if let Ok(mut message) = PANIC.lock() {
                *message = info.to_string();
            }
        }));
    });
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// What the last panic said. Empty when a trap had another cause.
#[unsafe(no_mangle)]
pub extern "C" fn panic_message() -> u64 {
    let message = PANIC.lock().map_or_default(|m| m.clone());
    hand_over(message.into_bytes())
}

/// Whether one team has clinched, and what it clinches by winning.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clinching_status(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, clinching::status)
}

/// What the next matchday can settle for one team.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clinching_matchday(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, clinching::matchday)
}

/// One-line clinching answers and exact finishes for one team.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clinching_answers(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, clinching_answers::answer)
}

/// One team's clinching page contents as HTML.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clinching_team(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, clinching_team::draw)
}

/// Decision Day clinching and elimination rows as HTML for contender teams.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clinching_decisions(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, clinching_team::decisions)
}

/// The chances of every finish, from many runs of the rest of the season.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn season_forecast(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, forecast::forecast)
}

/// Whether `season_forecast` could follow a request's playoff bracket.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn season_forecast_check(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, forecast::check)
}

/// Forecast Lab's forecast as HTML.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn forecast_lab(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, forecast_lab::draw)
}

/// Playoffs Forecast Lab's forecast as HTML.
///
/// # Safety
/// `request` and `len` must come from one [`alloc`] call, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn playoffs_forecast(request: *mut u8, len: usize) -> u64 {
    // SAFETY: the caller passes on what `alloc` gave it.
    answer(&unsafe { take(request, len) }, playoffs_forecast::draw)
}

unsafe fn take(request: *mut u8, len: usize) -> Box<[u8]> {
    // SAFETY: `alloc` made this box with this length.
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(request, len)) }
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
