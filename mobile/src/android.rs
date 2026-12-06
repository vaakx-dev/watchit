use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, Ordering};

use tauri::AppHandle;

static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
static SERVER_PORT: AtomicU16 = AtomicU16::new(0);

pub fn set_app_handle(handle: AppHandle) {
    let _ = APP_HANDLE.set(handle);
}

pub fn app_handle() -> Option<&'static AppHandle> {
    APP_HANDLE.get()
}

pub fn set_server_port(port: u16) {
    SERVER_PORT.store(port, Ordering::Relaxed);
}

pub fn server_port() -> u16 {
    SERVER_PORT.load(Ordering::Relaxed)
}

#[cfg(target_os = "android")]
pub fn with_env<T, F>(f: F) -> Result<T, String>
where
    F: for<'local> FnOnce(
        &mut jni::JNIEnv<'local>,
        &jni::objects::JObject<'local>,
    ) -> Result<T, String>,
{
    let android_context = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(android_context.vm().cast()) }
        .map_err(|err| err.to_string())?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|err| err.to_string())?;
    let context = unsafe { jni::objects::JObject::from_raw(android_context.context().cast()) };
    f(&mut env, &context)
}

#[cfg(target_os = "android")]
pub fn load_class<'local, 'obj>(
    env: &mut jni::JNIEnv<'local>,
    context: &jni::objects::JObject<'obj>,
    class_name: &str,
) -> Result<jni::objects::JClass<'local>, String> {
    use jni::objects::{JClass, JValue};

    let loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .map_err(|err| err.to_string())?
        .l()
        .map_err(|err| err.to_string())?;
    let name = env.new_string(class_name).map_err(|err| err.to_string())?;
    let class_obj = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )
        .map_err(|err| err.to_string())?
        .l()
        .map_err(|err| err.to_string())?;
    Ok(JClass::from(class_obj))
}
