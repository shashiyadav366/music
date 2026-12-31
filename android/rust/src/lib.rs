//! Phase 1 of the Android port: prove the desktop Rust core runs on a phone.
//!
//! The same `am-auth` crate the desktop app uses for Apple ID sign-in is
//! linked into `libam_android.so` and called from Java through JNI.
//! Later phases add sign-in, catalogue and playback behind the same bridge.

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

/// Returns a short proof string built by the Rust core itself:
/// the bridge version plus a live result from `am-auth`.
#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeVersion(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let storefront = am_auth::catalog_storefront(Some("143441"))
        .unwrap_or_else(|| "unknown".to_string());
    let text = format!(
        "Rust core am-android {} alive on Android | am-auth linked, storefront 143441 -> {}",
        env!("CARGO_PKG_VERSION"),
        storefront
    );
    match env.new_string(text) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}
