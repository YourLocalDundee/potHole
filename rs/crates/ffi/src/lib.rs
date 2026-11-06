//! JNI entry points for the phone, one call per action (PLAN-REWRITE.md "JNI boundary"). Each takes and gives plain
//! bytes (`wire`); the Kotlin side is `com.pothole.app.Core`. A panic becomes an error answer, never a crash across
//! the boundary.

pub mod backup;
pub mod phone;
pub mod place;
pub mod profile;
pub mod roads;
pub mod screens;
pub mod trackers;
pub mod trip_plan;
pub mod updates;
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

/// Runs `f` holding the lock. Nothing that waits on the network runs under it: the screens call Rust on their own
/// thread, and would freeze until the routing server answered.
fn with_phone<T>(f: impl FnOnce(&mut Phone) -> Result<T, String>) -> Result<T, String> {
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

/// `useLocalRoads(roads)`: routes and drive times are asked of `roads.call(action, requestJson): String?` (Kotlin's
/// `Roads`, valhalla-mobile with the downloaded road tiles) before any server; null clears it. Rust calls it on
/// whichever thread asks for a route, attaching that thread to the JVM when it isn't already.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_useLocalRoads<'l>(env: JNIEnv<'l>, _: JClass<'l>, roads: jni::objects::JObject<'l>) {
    if roads.is_null() {
        route::set_local(None);
        return;
    }
    let (Ok(vm), Ok(obj)) = (env.get_java_vm(), env.new_global_ref(&roads)) else { return };
    let vm = std::sync::Arc::new(vm);
    route::set_local(Some(std::sync::Arc::new(move |action: &str, body: &str| -> Option<String> {
        let mut env = vm.attach_current_thread().ok()?;
        let r = (|| -> jni::errors::Result<Option<String>> {
            let a = env.new_string(action)?;
            let b = env.new_string(body)?;
            let out = env
                .call_method(&obj, "call", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[(&a).into(), (&b).into()])?
                .l()?;
            if out.is_null() {
                return Ok(None);
            }
            let s: String = env.get_string(&JString::from(out))?.into();
            Ok(Some(s))
        })();
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        r.ok().flatten()
    })));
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
        let search = with_phone(|p| p.prepare(&request, None))?;
        let found = search.run()?;
        with_phone(|p| Ok(p.searched(found)))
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

/// `stateAt(request)`: the state a point is in (`place::state_at`). Asks Photon: not on the UI thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_stateAt<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| place::state_at(&request?));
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
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| {
        let request = request?;
        // Checking the alerts and the digest run the saved searches, which may ask the routing server.
        match request.first() {
            Some(12) => {
                let results = screens::ran(with_phone(|p| Ok(p.saved_runs(false)))?);
                with_phone(|p| p.alerts_checked(&results))
            }
            Some(19) => {
                let weekly = request.get(1) == Some(&1);
                let results = screens::ran(with_phone(|p| Ok(p.saved_runs(true)))?);
                with_phone(|p| Ok(p.digest(weekly, &results)))
            }
            _ => with_phone(|p| p.profile_op(&request)),
        }
    });
    give(&mut env, bytes)
}

/// `trip(request)`: the route through the cart's stores (`Phone::trip`). Asks the routing server, so not on the UI
/// thread, and not holding the lock while it waits.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_trip<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| {
        let request = request?;
        let ask = with_phone(|p| p.trip_ask(&request))?;
        let routed = ask.route()?;
        with_phone(|p| p.trip_answer(&ask, &routed))
    });
    give(&mut env, bytes)
}

/// `update(request)`: brings the phone's state files up to date from the server, or adds states
/// (`updates`, `Phone::update_answer`); then the saved searches' alerts run again. Downloads, so not on the UI thread,
/// and not holding the lock while it waits.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_update<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| {
        let request = request?;
        let ask = with_phone(|p| p.update_ask(&request))?;
        let fetched = ask.fetch();
        let done = with_phone(|p| p.update_done(fetched))?;
        let alerts = if done.changed() {
            let results = screens::ran(with_phone(|p| Ok(p.saved_runs(false)))?);
            let n = with_phone(|p| p.alerts_checked_count(&results))?;
            // The price trackers count today's numbers from the new files.
            let measured = trackers::measure(with_phone(|p| Ok(p.tracker_runs(&[])))?);
            with_phone(|p| p.tracked(measured))?;
            n
        } else {
            0
        };
        with_phone(|p| Ok(p.update_answer(&done, alerts)))
    });
    give(&mut env, bytes)
}

/// `trackers(request)`: the price trackers (`trackers`). Making one, counting them again and listing a tracker's items
/// run its searches, so not on the UI thread, and not holding the lock while they count.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_trackers<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| {
        let request = request?;
        match request.first() {
            Some(2 | 6 | 8) => {
                let ids = match request[0] {
                    2 => vec![with_phone(|p| p.tracker_new(&request))?],
                    8 => vec![with_phone(|p| p.tracker_add_store(&request))?],
                    _ => vec![],
                };
                let measured = trackers::measure(with_phone(|p| Ok(p.tracker_runs(&ids)))?);
                with_phone(|p| {
                    p.tracked(measured)?;
                    Ok(p.trackers_answer())
                })
            }
            Some(7) => {
                let (ask, baseline) = with_phone(|p| p.tracker_items_ask(&request))?;
                Ok(trackers::tracker_items(ask, baseline))
            }
            _ => with_phone(|p| p.trackers_op(&request)),
        }
    });
    give(&mut env, bytes)
}

/// `backup(request)`: one slice of the phone's own refresh from the sources (`backup`), with no lock held while it runs;
/// then, when a state file changed, the saved searches' alerts and the price trackers, as after an update.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_backup<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
    let request = env.convert_byte_array(&request).map_err(|e| e.to_string());
    let bytes = answer(|| {
        let request = request?;
        let ask = with_phone(|p| p.backup_ask(&request))?;
        let steps = ask.run();
        let (answer, changed) = with_phone(|p| p.backup_done(steps))?;
        if changed {
            let results = screens::ran(with_phone(|p| Ok(p.saved_runs(false)))?);
            with_phone(|p| p.alerts_checked_count(&results))?;
            let measured = trackers::measure(with_phone(|p| Ok(p.tracker_runs(&[])))?);
            with_phone(|p| p.tracked(measured))?;
        }
        Ok(answer)
    });
    give(&mut env, bytes)
}

/// `backupProgress()`: what the phone's own refresh is doing ("" when none runs). Needs no lock.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_backupProgress<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jbyteArray {
    let mut o = Out::ok();
    o.text(&backup::progress_text());
    give(&mut env, o.finish())
}

/// `updateProgress()`: what the running update is doing ("" when none runs), as text. Needs no lock.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_pothole_app_Core_updateProgress<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jbyteArray {
    let mut o = Out::ok();
    o.text(&updates::progress_text());
    give(&mut env, o.finish())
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
