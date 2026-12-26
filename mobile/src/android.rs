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
pub fn init_tls_verifier() -> Result<(), String> {
    let android_context = ndk_context::android_context();
    let vm = unsafe { jni_verifier::JavaVM::from_raw(android_context.vm().cast()) };
    vm.attach_current_thread(|env| -> Result<(), jni_verifier::errors::Error> {
        let context = unsafe {
            jni_verifier::objects::JObject::from_raw(env, android_context.context().cast())
        };
        rustls_platform_verifier::android::init_with_env(env, context)
    })
    .map_err(|err| err.to_string())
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

#[cfg(target_os = "android")]
pub fn with_class<T, F>(class_name: &str, f: F) -> Result<T, String>
where
    F: for<'local> FnOnce(
        &mut jni::JNIEnv<'local>,
        &jni::objects::JObject<'local>,
        jni::objects::JClass<'local>,
    ) -> Result<T, String>,
{
    with_env(|env, context| {
        let class = load_class(env, context, class_name)?;
        f(env, context, class)
    })
}

#[cfg(target_os = "android")]
fn jobject_to_string<'local>(
    env: &mut jni::JNIEnv<'local>,
    obj: jni::objects::JObject<'local>,
) -> Result<String, String> {
    if obj.is_null() {
        return Ok(String::new());
    }
    let jstr = jni::objects::JString::from(obj);
    let value = env.get_string(&jstr).map_err(|err| err.to_string())?;
    Ok(String::from(value))
}

#[cfg(target_os = "android")]
pub fn call_void(class_name: &str, method: &str) -> Result<(), String> {
    with_class(class_name, |env, _context, class| {
        env.call_static_method(class, method, "()V", &[])
            .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_bool(class_name: &str, method: &str, value: bool) -> Result<(), String> {
    with_class(class_name, |env, _context, class| {
        env.call_static_method(
            class,
            method,
            "(Z)V",
            &[jni::objects::JValue::Bool(u8::from(value))],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_f32(class_name: &str, method: &str, value: f32) -> Result<(), String> {
    with_class(class_name, |env, _context, class| {
        env.call_static_method(class, method, "(F)V", &[jni::objects::JValue::Float(value)])
            .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_i64(class_name: &str, method: &str, value: i64) -> Result<(), String> {
    with_class(class_name, |env, _context, class| {
        env.call_static_method(class, method, "(J)V", &[jni::objects::JValue::Long(value)])
            .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_str(class_name: &str, method: &str, value: &str) -> Result<(), String> {
    with_class(class_name, |env, _context, class| {
        let arg = env.new_string(value).map_err(|err| err.to_string())?;
        env.call_static_method(
            class,
            method,
            "(Ljava/lang/String;)V",
            &[jni::objects::JValue::Object(&arg)],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_context(class_name: &str, method: &str) -> Result<(), String> {
    with_class(class_name, |env, context, class| {
        env.call_static_method(
            class,
            method,
            "(Landroid/content/Context;)V",
            &[jni::objects::JValue::Object(context)],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_context_bool(class_name: &str, method: &str, value: bool) -> Result<(), String> {
    with_class(class_name, |env, context, class| {
        env.call_static_method(
            class,
            method,
            "(Landroid/content/Context;Z)V",
            &[
                jni::objects::JValue::Object(context),
                jni::objects::JValue::Bool(u8::from(value)),
            ],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_context_f32(class_name: &str, method: &str, value: f32) -> Result<(), String> {
    with_class(class_name, |env, context, class| {
        env.call_static_method(
            class,
            method,
            "(Landroid/content/Context;F)V",
            &[
                jni::objects::JValue::Object(context),
                jni::objects::JValue::Float(value),
            ],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_void_context_str(class_name: &str, method: &str, value: &str) -> Result<(), String> {
    with_class(class_name, |env, context, class| {
        let arg = env.new_string(value).map_err(|err| err.to_string())?;
        env.call_static_method(
            class,
            method,
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[
                jni::objects::JValue::Object(context),
                jni::objects::JValue::Object(&arg),
            ],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(target_os = "android")]
pub fn call_f32_context(class_name: &str, method: &str) -> Result<f32, String> {
    with_class(class_name, |env, context, class| {
        env.call_static_method(
            class,
            method,
            "(Landroid/content/Context;)F",
            &[jni::objects::JValue::Object(context)],
        )
        .map_err(|err| err.to_string())?
        .f()
        .map_err(|err| err.to_string())
    })
}

#[cfg(target_os = "android")]
pub fn call_bool_context(class_name: &str, method: &str) -> Result<bool, String> {
    with_class(class_name, |env, context, class| {
        env.call_static_method(
            class,
            method,
            "(Landroid/content/Context;)Z",
            &[jni::objects::JValue::Object(context)],
        )
        .map_err(|err| err.to_string())?
        .z()
        .map_err(|err| err.to_string())
    })
}

#[cfg(target_os = "android")]
pub fn call_string(class_name: &str, method: &str) -> Result<String, String> {
    with_class(class_name, |env, _context, class| {
        let obj = env
            .call_static_method(class, method, "()Ljava/lang/String;", &[])
            .map_err(|err| err.to_string())?
            .l()
            .map_err(|err| err.to_string())?;
        jobject_to_string(env, obj)
    })
}

#[cfg(target_os = "android")]
pub fn call_string_context(class_name: &str, method: &str) -> Result<String, String> {
    with_class(class_name, |env, context, class| {
        let obj = env
            .call_static_method(
                class,
                method,
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[jni::objects::JValue::Object(context)],
            )
            .map_err(|err| err.to_string())?
            .l()
            .map_err(|err| err.to_string())?;
        jobject_to_string(env, obj)
    })
}

#[cfg(target_os = "android")]
pub fn call_string_context_str(class_name: &str, method: &str, value: &str) -> Result<String, String> {
    with_class(class_name, |env, context, class| {
        let arg = env.new_string(value).map_err(|err| err.to_string())?;
        let obj = env
            .call_static_method(
                class,
                method,
                "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;",
                &[
                    jni::objects::JValue::Object(context),
                    jni::objects::JValue::Object(&arg),
                ],
            )
            .map_err(|err| err.to_string())?
            .l()
            .map_err(|err| err.to_string())?;
        jobject_to_string(env, obj)
    })
}
