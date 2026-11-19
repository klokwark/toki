//! Android glue on the Rust side (the Java side: scripts/android/, built by
//! scripts/build_apk.sh).
//!
//! * `quad_main`: miniquad's activity calls it once the app starts; it runs the game's `main`
//!   (which hands the frame loop to miniquad's own thread and returns).
//! * `init`: hands the JavaVM and the activity to `ndk-context`, which the audio backend (cpal on
//!   AAudio) and link opening need.
//! * `tokiOpenFile`: the activity copied a `.toki` another app handed over ("Open with Toki",
//!   "Share") into the app's cache; the game imports it on its next frame.
//!
//! The app's folders arrive before any of this as environment variables (HOME, XDG_*,
//! TOKI_FOLDER), set by the activity, so `dirs` finds the app's private storage.

use macroquad::miniquad::native::android::{attach_jni_env, ndk_sys, ACTIVITY};
use std::ffi::{c_void, CStr};

#[no_mangle]
pub extern "C" fn quad_main() {
    crate::main();
}

/// Call first thing in `main`.
pub fn init() {
    // SAFETY: miniquad set ACTIVITY (a global reference) before calling quad_main, and this runs
    // on the activity's thread with a JNI environment attached.
    unsafe {
        let env = attach_jni_env();
        let mut vm: *mut ndk_sys::JavaVM = std::ptr::null_mut();
        if let Some(get_vm) = (**env).GetJavaVM {
            get_vm(env, &mut vm);
        }
        let activity = ACTIVITY;
        if !vm.is_null() && !activity.is_null() {
            ndk_context::initialize_android_context(vm as *mut c_void, activity as *mut c_void);
        }
    }
}

/// `MainActivity.tokiPaused(boolean)`: the activity was paused / resumed.
#[no_mangle]
pub extern "C" fn Java_com_klokwark_toki_MainActivity_tokiPaused(_env: *mut ndk_sys::JNIEnv, _class: ndk_sys::jclass, paused: ndk_sys::jboolean) {
    crate::mobile::set_app_paused(paused != 0);
}

/// `MainActivity.tokiOpenFile(String path)`.
#[no_mangle]
pub extern "C" fn Java_com_klokwark_toki_MainActivity_tokiOpenFile(env: *mut ndk_sys::JNIEnv, _class: ndk_sys::jclass, path: ndk_sys::jstring) {
    if env.is_null() || path.is_null() {
        return;
    }
    // SAFETY: a live JNI call with a Java string; the UTF chars are released before returning.
    let p = unsafe {
        let (get, release) = match ((**env).GetStringUTFChars, (**env).ReleaseStringUTFChars) {
            (Some(g), Some(r)) => (g, r),
            _ => return,
        };
        let chars = get(env, path, std::ptr::null_mut());
        if chars.is_null() {
            return;
        }
        let s = CStr::from_ptr(chars).to_string_lossy().into_owned();
        release(env, path, chars);
        s
    };
    crate::level::queue_open(p.into());
}
