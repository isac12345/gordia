//! Jembatan tipis ke Kotlin: notifikasi pairing, mDNS, dan tombol Back.
use crate::engine;
use jni::objects::{JClass, JObject, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::{JNIEnv, JavaVM};
use slint::android::AndroidApp;
use std::{path::Path, sync::{atomic::Ordering, Mutex}};

static APP: Mutex<Option<AndroidApp>> = Mutex::new(None);

/// Panggil method tanpa argumen di GordiaActivity.
pub fn call(method: &str) {
    let Some(app) = APP.lock().ok().and_then(|a| a.clone()) else { return };
    // Pointer berasal dari android-activity dan hidup selama Activity hidup.
    let Ok(vm) = (unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }) else { return };
    let Ok(mut env) = vm.attach_current_thread() else { return };
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    if env.call_method(&activity, method, "()V", &[]).is_err() { let _ = env.exception_clear(); }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let Some(dir) = app.internal_data_path() else { return };
    if let Ok(mut a) = APP.lock() { *a = Some(app.clone()); }
    if slint::android::init(app).is_err() { return; }
    let _ = crate::start(dir);
}

fn text(env: &mut JNIEnv, s: &JString) -> String { env.get_string(s).map(Into::into).unwrap_or_default() }
fn reply(env: &mut JNIEnv, r: Result<String, String>) -> jstring {
    // Kosong = sukses; selain itu pesan gagal.
    let msg = r.err().unwrap_or_default();
    env.new_string(msg).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_id_gordia_app_Bridge_nativeStage<'a>(mut env: JNIEnv<'a>, _: JClass<'a>, stage: jint, message: JString<'a>) {
    let message = text(&mut env, &message);
    crate::push_stage(stage, message);
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_id_gordia_app_Bridge_nativePair<'a>(mut env: JNIEnv<'a>, _: JClass<'a>, dir: JString<'a>, code: JString<'a>, port: jint) -> jstring {
    let (dir, code) = (text(&mut env, &dir), text(&mut env, &code));
    engine::init(Path::new(&dir));
    let r = std::panic::catch_unwind(|| engine::pair(&format!("127.0.0.1:{port}"), &code)).unwrap_or_else(|_| Err("pairing gagal".into()));
    reply(&mut env, r)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_id_gordia_app_Bridge_nativeConnect<'a>(mut env: JNIEnv<'a>, _: JClass<'a>, dir: JString<'a>, host: JString<'a>, port: jint) -> jstring {
    let (dir, host) = (text(&mut env, &dir), text(&mut env, &host));
    engine::init(Path::new(&dir));
    let r = std::panic::catch_unwind(|| {
        engine::connect(&format!("127.0.0.1:{port}")).or_else(|_| engine::connect(&format!("{host}:{port}")))
    }).unwrap_or_else(|_| Err("gagal terhubung".into()));
    if let Ok(m) = &r { crate::push_connected(m.clone()); }
    reply(&mut env, r)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_id_gordia_app_Bridge_nativeBack<'a>(_: JNIEnv<'a>, _: JClass<'a>) -> jboolean {
    if !crate::CAN_BACK.load(Ordering::Relaxed) { return 0; }
    crate::push_back();
    1
}
