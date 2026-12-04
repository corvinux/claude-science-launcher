//! Android entry point (preview build, see `android/`).
//!
//! The app's private data folder stands in for the home folder: `config.toml`, the launcher's
//! own SSH key and `known_hosts` all live there, out of reach of other apps. The worker (`url`,
//! `setup`) is this same program built as an executable and shipped as the native library
//! `libcslworker.so`, because Android runs executables only from the app's native library folder.
//!
//! While connected, a foreground service (`android/java/…/TunnelService.java`) keeps the process
//! running: otherwise Android suspends the launcher as soon as the browser comes to the front,
//! and the tunnel the browser needs goes with it.
use jni::objects::{JObject, JValue};
use jni::{JavaVM, jni_sig, jni_str};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::platform::android::activity::AndroidApp;

/// Setup defaults built into this APK (`CSL_SETUP_DEFAULTS` in android/build.sh), written as
/// `setup-defaults.toml` beside the configuration on every start, so an updated APK brings its
/// defaults along.
const BUILT_IN_SETUP_DEFAULTS: Option<&str> = option_env!("CSL_SETUP_DEFAULTS_TOML");

/// File name of the worker executable in the native library folder (`android/build.sh`).
const WORKER_LIBRARY: &str = "libcslworker.so";
/// File name of the GUI library that Android loads (`[lib] name` in `android/Cargo.toml`).
const GUI_LIBRARY: &str = "libclaude_science_launcher.so";
/// The foreground service's class (`android/java/…/TunnelService.java`).
const TUNNEL_SERVICE: &str = "io.github.corvinux.claude_science_launcher.TunnelService";

/// The running app, for the JNI calls of [`keep_running_while`].
static APP: OnceLock<AndroidApp> = OnceLock::new();
/// Whether the tunnel service was last asked to run.
static SERVICE_RUNNING: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    let Some(data_dir) = app.internal_data_path() else {
        log::error!("Android gave no internal data folder; cannot store the configuration");
        return;
    };
    let _ = APP.set(app.clone());
    // SAFETY: nothing in this process reads the environment concurrently: the GUI, its
    // threads and the workers (which inherit HOME) all start after this line.
    unsafe { std::env::set_var("HOME", &data_dir) };
    let result = crate::config::resolve_config_path(None)
        .map_err(anyhow::Error::from)
        .and_then(|config_path| {
            if let Err(err) = install_setup_defaults(&config_path) {
                log::warn!("Could not write the built-in setup defaults: {err}");
            }
            crate::gui::run_android(app, config_path, &data_dir)
        });
    if let Err(err) = result {
        log::error!("{err:#}");
    }
}

fn install_setup_defaults(config_path: &Path) -> std::io::Result<()> {
    let Some(text) = BUILT_IN_SETUP_DEFAULTS else {
        return Ok(());
    };
    let path = config_path.with_file_name(crate::setup::DEFAULTS_FILE);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

/// Runs the tunnel service while `connected` (connecting and reconnecting included), so Android
/// keeps the launcher running in the background; called by the GUI on every frame, it only acts
/// on a change.
pub fn keep_running_while(connected: bool) {
    if SERVICE_RUNNING.swap(connected, Ordering::Relaxed) == connected {
        return;
    }
    let Some(app) = APP.get() else {
        return;
    };
    if let Err(err) = set_tunnel_service(app, connected) {
        log::error!(
            "Could not {} the tunnel service: {err}",
            if connected { "start" } else { "stop" }
        );
    }
}

fn set_tunnel_service(app: &AndroidApp, running: bool) -> jni::errors::Result<()> {
    // SAFETY: android-activity hands out this process's JavaVM, valid for the process lifetime.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        // SAFETY: a global reference to the activity, owned by android-activity and valid while
        // the app runs; a plain JObject never deletes the reference it wraps.
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        // The app's own class loader: a native thread's default one knows only the system classes.
        let loader = env
            .call_method(
                &activity,
                jni_str!("getClassLoader"),
                jni_sig!("()Ljava/lang/ClassLoader;"),
                &[],
            )?
            .l()?;
        let name = env.new_string(TUNNEL_SERVICE)?;
        let class = env
            .call_method(
                &loader,
                jni_str!("loadClass"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                &[JValue::Object(&name)],
            )?
            .l()?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/Class;)V"),
            &[JValue::Object(&activity), JValue::Object(&class)],
        )?;
        if running {
            env.call_method(
                &activity,
                jni_str!("startForegroundService"),
                jni_sig!("(Landroid/content/Intent;)Landroid/content/ComponentName;"),
                &[JValue::Object(&intent)],
            )?;
        } else {
            env.call_method(
                &activity,
                jni_str!("stopService"),
                jni_sig!("(Landroid/content/Intent;)Z"),
                &[JValue::Object(&intent)],
            )?;
        }
        Ok(())
    })
}

/// The worker executable: `libcslworker.so` next to the GUI library in the native library folder.
pub fn worker_executable() -> std::io::Result<PathBuf> {
    let maps = std::fs::read_to_string("/proc/self/maps")?;
    library_dir(&maps)
        .map(|dir| dir.join(WORKER_LIBRARY))
        .ok_or_else(|| std::io::Error::other(format!("{GUI_LIBRARY} not found in /proc/self/maps")))
}

/// The folder of the mapped GUI library, from the text of `/proc/self/maps`.
fn library_dir(maps: &str) -> Option<&Path> {
    maps.lines()
        .filter_map(|line| line.split_whitespace().nth(5))
        .find(|path| path.ends_with(&format!("/{GUI_LIBRARY}")))
        .and_then(|path| Path::new(path).parent())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_native_library_folder() {
        let maps = "\
7a0000-7a1000 r--p 00000000 fd:00 1 /system/lib64/libc.so
7b0000-7b9000 r-xp 00000000 fd:00 2 /data/app/~~x==/io.github.corvinux-y==/lib/arm64/libclaude_science_launcher.so
7c0000-7c1000 rw-p 00000000 00:00 0
";
        assert_eq!(
            library_dir(maps),
            Some(Path::new(
                "/data/app/~~x==/io.github.corvinux-y==/lib/arm64"
            ))
        );
        assert_eq!(library_dir("7c0000-7c1000 rw-p 00000000 00:00 0\n"), None);
    }
}
