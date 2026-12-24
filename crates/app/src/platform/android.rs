//! Android: file picking and saving through the Kotlin helper in `android/MainActivity.kt`.
//!
//! Rust calls the activity's `@Keep` methods through JNI. The activity answers through
//! [`Java_dev_dioxus_main_MainActivity_nativeReply`], which completes the matching one-shot channel.
//! Picked files are copied by Kotlin into a fresh cache folder, so the rest of the app only sees paths.

use super::{Picked, fresh_pick_dir};
use jni::objects::{JObject, JObjectArray, JString, JValue};
use jni::sys::jint;
use jni::{JNIEnv, JavaVM};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use tokio::sync::{Notify, oneshot};

unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

/// Writes a line to logcat (`adb logcat -s OpoTester`).
pub fn log(message: &str) {
    let text = std::ffi::CString::new(message.replace('\0', " ")).unwrap_or_default();
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe { __android_log_write(4, c"OpoTester".as_ptr(), text.as_ptr()) };
}

/// Sends panics to logcat: stderr goes nowhere on Android.
pub fn init_logging() {
    std::panic::set_hook(Box::new(|info| log(&format!("panic: {info}"))));
}

// Must match the constants in MainActivity.kt.
const KIND_FILES: jint = 0;
const KIND_CANCELLED: jint = 1;
const KIND_ERROR: jint = 2;
const KIND_SAVE_TARGET: jint = 3;

enum Reply {
    Files(Vec<Picked>),
    Cancelled,
    Error(String),
    SaveTarget(String),
}

static NEXT_ID: AtomicI32 = AtomicI32::new(1);
static PENDING: Mutex<Option<HashMap<i32, oneshot::Sender<Reply>>>> = Mutex::new(None);
static BACK: OnceLock<Notify> = OnceLock::new();

fn back() -> &'static Notify {
    BACK.get_or_init(Notify::new)
}

fn register() -> (i32, oneshot::Receiver<Reply>) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    PENDING.lock().unwrap().get_or_insert_with(HashMap::new).insert(id, tx);
    (id, rx)
}

fn forget(id: i32) {
    if let Some(map) = PENDING.lock().unwrap().as_mut() {
        map.remove(&id);
    }
}

/// Runs `f` with a JNI environment attached to this thread and the activity object.
fn with_activity<R>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>) -> Result<R, String> {
    let ctx = ndk_context::android_context();
    // SAFETY: `ndk_context` holds the process's JavaVM and a global reference to the activity,
    // both valid for as long as the app runs.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    let result = f(&mut env, &activity);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result.map_err(|e| e.to_string())
}

fn string_result(env: &mut JNIEnv, value: JObject) -> jni::errors::Result<Option<String>> {
    if value.is_null() {
        return Ok(None);
    }
    let s: String = env.get_string(&JString::from(value))?.into();
    Ok(Some(s))
}

fn call_string(method: &str) -> Result<String, String> {
    with_activity(|env, activity| {
        let v = env.call_method(activity, method, "()Ljava/lang/String;", &[])?.l()?;
        Ok(string_result(env, v)?.unwrap_or_default())
    })
}

pub fn data_dir() -> PathBuf {
    match call_string("dataDirPath") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => PathBuf::from("/data/local/tmp/OpoTester"),
    }
}

pub fn cache_dir() -> PathBuf {
    match call_string("cacheDirPath") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => std::env::temp_dir().join("OpoTester"),
    }
}

pub async fn pick_files(_title: &str, _filter_name: &str, _exts: &[&str], multiple: bool) -> Vec<Picked> {
    let Ok(dir) = fresh_pick_dir() else { return Vec::new() };
    let (id, rx) = register();
    let dir_text = dir.display().to_string();
    log(&format!("pick_files: request {id} into {dir_text}"));
    let started = with_activity(|env, activity| {
        let dir = env.new_string(&dir_text)?;
        env.call_method(activity, "pickFiles", "(IZLjava/lang/String;)V", &[JValue::Int(id), JValue::Bool(multiple.into()), JValue::Object(&dir)])?;
        Ok(())
    });
    if started.is_err() {
        forget(id);
        return Vec::new();
    }
    match rx.await {
        Ok(Reply::Files(files)) => files,
        _ => Vec::new(),
    }
}

/// Android has no folder access in this app: the user picks files instead.
pub async fn pick_folder(_title: &str) -> Option<PathBuf> {
    None
}

pub async fn save_with<F, Fut>(suggested_name: &str, _filter_name: &str, ext: &str, produce: F) -> Option<Result<String, String>>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Vec<u8>, String>>,
{
    let mime = match ext {
        "json" => "application/json",
        "csv" => "text/csv",
        _ => "application/octet-stream",
    };
    let (id, rx) = register();
    let started = with_activity(|env, activity| {
        let name = env.new_string(suggested_name)?;
        let mime = env.new_string(mime)?;
        env.call_method(activity, "chooseSaveLocation", "(ILjava/lang/String;Ljava/lang/String;)V", &[JValue::Int(id), JValue::Object(&name), JValue::Object(&mime)])?;
        Ok(())
    });
    if let Err(e) = started {
        forget(id);
        return Some(Err(e));
    }
    let shown = match rx.await {
        Ok(Reply::SaveTarget(name)) => name,
        Ok(Reply::Error(e)) => return Some(Err(e)),
        _ => return None,
    };
    log(&format!("save_with: request {id} target «{shown}», producing content"));
    let bytes = match produce().await {
        Ok(b) => b,
        Err(e) => return Some(Err(e)),
    };
    let scratch = super::cache_dir().join(format!("save-{id}.tmp"));
    if let Err(e) = tokio::fs::write(&scratch, &bytes).await {
        return Some(Err(e.to_string()));
    }
    log(&format!("save_with: {} bytes written to {}", bytes.len(), scratch.display()));
    let source = scratch.display().to_string();
    let copied = tokio::task::spawn_blocking(move || {
        with_activity(|env, activity| {
            let src = env.new_string(&source)?;
            let v = env.call_method(activity, "copyToSaved", "(ILjava/lang/String;)Ljava/lang/String;", &[JValue::Int(id), JValue::Object(&src)])?.l()?;
            string_result(env, v)
        })
    })
    .await;
    let _ = tokio::fs::remove_file(&scratch).await;
    log(&format!("save_with: copy result {:?}", copied.as_ref().map(|r| r.as_ref().map(|o| o.clone()))));
    Some(match copied {
        Ok(Ok(None)) => Ok(format!("Guardado como «{shown}»")),
        Ok(Ok(Some(e))) | Ok(Err(e)) => Err(e),
        Err(e) => Err(e.to_string()),
    })
}

/// Completes when the user presses the system back button.
pub async fn wait_back() {
    back().notified().await;
}

/// Sends the app to the background (what back does on the first screen).
pub fn leave_app() {
    let _ = with_activity(|env, activity| env.call_method(activity, "leaveApp", "()V", &[]).map(|_| ()));
}

pub fn keep_screen_on(on: bool) {
    let _ = with_activity(|env, activity| env.call_method(activity, "keepScreenOn", "(Z)V", &[JValue::Bool(on.into())]).map(|_| ()));
}

fn read_strings(env: &mut JNIEnv, array: &JObjectArray) -> Vec<String> {
    if array.is_null() {
        return Vec::new();
    }
    let len = env.get_array_length(array).unwrap_or(0);
    (0..len)
        .filter_map(|i| {
            let obj = env.get_object_array_element(array, i).ok()?;
            string_result(env, obj).ok().flatten()
        })
        .collect()
}

/// Called by `MainActivity.nativeReply` when a picker or save screen finishes.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeReply<'l>(mut env: JNIEnv<'l>, _this: JObject<'l>, id: jint, kind: jint, names: JObjectArray<'l>, paths: JObjectArray<'l>, message: JString<'l>) {
    let text = if message.is_null() { String::new() } else { env.get_string(&message).map(String::from).unwrap_or_default() };
    let reply = match kind {
        KIND_FILES => {
            let names = read_strings(&mut env, &names);
            let paths = read_strings(&mut env, &paths);
            Reply::Files(names.into_iter().zip(paths).map(|(name, path)| Picked { name, path: PathBuf::from(path) }).collect())
        }
        KIND_CANCELLED => Reply::Cancelled,
        KIND_SAVE_TARGET => Reply::SaveTarget(read_strings(&mut env, &names).into_iter().next().unwrap_or_default()),
        KIND_ERROR => Reply::Error(text),
        _ => Reply::Error(format!("respuesta desconocida del sistema ({kind})")),
    };
    let sender = PENDING.lock().unwrap().as_mut().and_then(|m| m.remove(&id));
    if let Some(tx) = sender {
        let _ = tx.send(reply);
    }
}

/// Called by `MainActivity.nativeBack` when the system back gesture or button is used.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_dioxus_main_MainActivity_nativeBack<'l>(_env: JNIEnv<'l>, _this: JObject<'l>) {
    back().notify_one();
}
