//! JNI entry points for the phone, one call per action (PLAN-REWRITE.md "JNI boundary"). Each takes and gives plain
//! bytes (`wire`); the Kotlin side is `com.pothole.app.Core`. A panic becomes an error answer, never a crash across
//! the boundary.

pub mod phone;
pub mod place;
pub mod profile;
pub mod roads;
pub mod screens;
pub mod trip_plan;
pub mod wire;

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::jbyteArray;
use jni::JNIEnv;
use phone::Phone;
use std::path::Path;
use std::sync::Mutex;
use wire::Out;

/// The phone's state files, once `open` has run.
static PHONE: Mutex<Option<Phone>> = Mutex::new(None);

/// Runs `f`, turning an error or a panic into an error answer.
fn answer(f: impl FnOnce() -> Result<Vec<u8>, String>) -> Vec<u8> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(message)) => Out::error(&message),
        Err(p) => Out::error(p.downcast_ref::<&str>().copied().or(p.downcast_ref::<String>().map(String::as_str)).unwrap_or("Rust panicked")),
    }
}

fn give(env: &mut JNIEnv, bytes: Vec<u8>) -> jbyteArray {
    env.byte_array_from_slice(&bytes).map_or(std::ptr::null_mut(), |a| a.into_raw())
}

fn string(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s).map(String::from).map_err(|e| e.to_string())
}

fn with_phone(f: impl FnOnce(&mut Phone) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    let mut p = PHONE.lock().unwrap_or_else(|e| e.into_inner());
    f(p.as_mut().ok_or("open hasn't run")?)
}

/// `open(filesDir)`: the states on the phone (`Phone::states`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_open<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, dir: JString<'l>) -> jbyteArray {
    let dir = string(&mut env, &dir);
    let bytes = answer(|| {
        let phone = Phone::open(Path::new(&dir?))?;
        let states = phone.states();
        *PHONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(phone);
        Ok(states)
    });
    give(&mut env, bytes)
}

/// `importState(path)`: takes in a downloaded state file, then gives the states on the phone.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_importState<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, path: JString<'l>) -> jbyteArray {
    let path = string(&mut env, &path);
    let bytes = answer(|| {
        let path = path?;
        with_phone(|p| {
            p.import(Path::new(&path))?;
            Ok(p.states())
        })
    });
    give(&mut env, bytes)
}

/// `search(request)`: one search's rows (`Phone::search`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_search<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| {
        let request = request?;
        with_phone(|p| p.search(&request))
    });
    give(&mut env, bytes)
}

/// `places(request)`: places matching typed text, from Photon or zippopotam.us (`place::places`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_places<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| place::places(&request?));
    give(&mut env, bytes)
}

/// The other screens' calls on the phone (`screens`): `product`, `deals`, `reports` and `profile`.
fn with_request(env: &mut JNIEnv, request: &JByteArray, f: impl FnOnce(&mut Phone, &[u8]) -> Result<Vec<u8>, String>) -> jbyteArray {
    let request = env.convert_byte_array(request).map_err(|e| e.to_string());
    let bytes = answer(|| {
        let request = request?;
        with_phone(|p| f(p, &request))
    });
    give(env, bytes)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_product<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    with_request(&mut env, &request, |p, r| p.product(r))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_deals<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    with_request(&mut env, &request, |p, r| p.deals(r))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_reports<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    with_request(&mut env, &request, |p, r| p.reports(r))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_profile<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    with_request(&mut env, &request, |p, r| p.profile_op(r))
}

/// `trip(request)`: the route through the cart's stores (`Phone::trip`). Asks the routing server, so not on the UI
/// thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_trip<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    with_request(&mut env, &request, |p, r| p.trip(r))
}

/// `layers()`: the state's outline and cameras for the map (`Phone::layers`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_layers<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jbyteArray {
    let bytes = answer(|| with_phone(|p| p.layers()));
    give(&mut env, bytes)
}

/// `states()`: the states on the phone (`Phone::states`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_states<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jbyteArray {
    let bytes = answer(|| with_phone(|p| Ok(p.states())));
    give(&mut env, bytes)
}

/// `shape(line)`: a drawn outline as one whole shape (`phone::shape`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_shape<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| phone::shape(&request?));
    give(&mut env, bytes)
}

/// `circle(pin)`: a pin and its miles as a ring for the map (`phone::circle`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_circle<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| phone::circle(&request?));
    give(&mut env, bytes)
}
