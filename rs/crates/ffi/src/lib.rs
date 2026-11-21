//! The phone's calls into Rust, one per action (PLAN-REWRITE.md "JNI boundary"). Each takes and gives plain bytes
//! (`wire`). `core` does the work and is the same on every phone; Android reaches it through the JNI functions below
//! (the Kotlin side is `com.pothole.app.Core`), iOS through the C functions in `c_api` (`pothole_call`, the Swift side
//! is `Core.swift`). A panic becomes an error answer, never a crash across the boundary.

pub mod backup;
pub mod c_api;
pub mod core;
pub mod phone;
pub mod place;
pub mod profile;
pub mod remembered;
pub mod roads;
pub mod screens;
pub mod trackers;
pub mod trip_plan;
pub mod updates;
pub mod wire;

#[cfg(not(target_os = "ios"))]
mod jni_api {
    use crate::core::{self, Op};
    use jni::objects::{JByteArray, JClass, JString};
    use jni::sys::jbyteArray;
    use jni::JNIEnv;

    fn give(env: &mut JNIEnv, bytes: Vec<u8>) -> jbyteArray {
        env.byte_array_from_slice(&bytes).map_or(std::ptr::null_mut(), |a| a.into_raw())
    }

    fn string(env: &mut JNIEnv, s: &JString) -> Result<Vec<u8>, String> {
        env.get_string(s).map(|s| String::from(s).into_bytes()).map_err(|e| e.to_string())
    }

    fn bytes(env: &mut JNIEnv, request: &JByteArray) -> Result<Vec<u8>, String> {
        env.convert_byte_array(request).map_err(|e| e.to_string())
    }

    /// A JNI function taking a string (a folder or a file's path).
    macro_rules! with_text {
        ($name:ident, $op:expr) => {
            #[unsafe(no_mangle)]
            pub extern "system" fn $name<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, text: JString<'l>) -> jbyteArray {
                let input = string(&mut env, &text);
                let out = core::call_with($op, input);
                give(&mut env, out)
            }
        };
    }

    /// A JNI function taking a request's bytes.
    macro_rules! with_bytes {
        ($name:ident, $op:expr) => {
            #[unsafe(no_mangle)]
            pub extern "system" fn $name<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, request: JByteArray<'l>) -> jbyteArray {
                let input = bytes(&mut env, &request);
                let out = core::call_with($op, input);
                give(&mut env, out)
            }
        };
    }

    /// A JNI function taking nothing.
    macro_rules! with_nothing {
        ($name:ident, $op:expr) => {
            #[unsafe(no_mangle)]
            pub extern "system" fn $name<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jbyteArray {
                let out = core::call($op, &[]);
                give(&mut env, out)
            }
        };
    }

    with_text!(Java_com_pothole_app_Core_open, Op::Open);
    with_text!(Java_com_pothole_app_Core_openQuiet, Op::OpenQuiet);
    with_text!(Java_com_pothole_app_Core_importState, Op::ImportState);
    with_bytes!(Java_com_pothole_app_Core_search, Op::Search);
    with_bytes!(Java_com_pothole_app_Core_places, Op::Places);
    with_bytes!(Java_com_pothole_app_Core_stateAt, Op::StateAt);
    with_bytes!(Java_com_pothole_app_Core_warm, Op::Warm);
    with_bytes!(Java_com_pothole_app_Core_rest, Op::Rest);
    with_bytes!(Java_com_pothole_app_Core_product, Op::Product);
    with_bytes!(Java_com_pothole_app_Core_store, Op::Store);
    with_bytes!(Java_com_pothole_app_Core_suggest, Op::Suggest);
    with_bytes!(Java_com_pothole_app_Core_deals, Op::Deals);
    with_bytes!(Java_com_pothole_app_Core_reports, Op::Reports);
    with_bytes!(Java_com_pothole_app_Core_profile, Op::Profile);
    with_bytes!(Java_com_pothole_app_Core_trip, Op::Trip);
    with_bytes!(Java_com_pothole_app_Core_update, Op::Update);
    with_bytes!(Java_com_pothole_app_Core_trackers, Op::Trackers);
    with_bytes!(Java_com_pothole_app_Core_backup, Op::Backup);
    with_nothing!(Java_com_pothole_app_Core_backupProgress, Op::BackupProgress);
    with_nothing!(Java_com_pothole_app_Core_updateProgress, Op::UpdateProgress);
    with_nothing!(Java_com_pothole_app_Core_layers, Op::Layers);
    with_nothing!(Java_com_pothole_app_Core_states, Op::States);
    with_bytes!(Java_com_pothole_app_Core_shape, Op::Shape);
    with_bytes!(Java_com_pothole_app_Core_circle, Op::Circle);
}
