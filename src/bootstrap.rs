use crate::log_buffer::{BufferLayer, LogBuffer};
use std::path::PathBuf;
use std::{env, ffi::OsString};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[derive(Clone)]
pub struct AppEnvironment {
    pub exe_dir: PathBuf,
    pub data_dir: PathBuf,
    pub libs_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl AppEnvironment {
    pub fn new() -> Self {
        let exe_dir = if let Ok(appimage_path) = env::var("APPIMAGE") {
            PathBuf::from(appimage_path)
                .parent()
                .expect("APPIMAGE path has no parent directory")
                .to_path_buf()
        } else {
            env::current_exe()
                .expect("failed to determine executable path")
                .parent()
                .expect("executable path has no parent directory")
                .to_path_buf()
        };

        #[cfg(target_os = "linux")]
        let installed_base = env::var_os("HOME")
            .map(PathBuf::from)
            .expect("HOME environment variable not set")
            .join(".local/share/sonostyle-translation");
        #[cfg(target_os = "windows")]
        let installed_base = env::var_os("APPDATA")
            .map(PathBuf::from)
            .expect("APPDATA environment variable not set")
            .join("sonostyle-translation");

        let dev_base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        let data_dir = {
            let portable = exe_dir.join("data");
            let installed = installed_base.clone();
            let dev = dev_base.join("data");

            if portable.exists() {
                portable
            } else if installed.exists() {
                installed
            } else {
                dev
            }
        };

        let libs_dir = {
            let portable = exe_dir.join("libs");
            let installed = installed_base.join("libs");
            let dev = dev_base.join("libs");

            if portable.exists() {
                portable
            } else if installed.exists() {
                installed
            } else {
                dev
            }
        };

        let cache_dir = {
            let portable = exe_dir.join(".cache");
            let installed = installed_base.join(".cache");
            let dev = dev_base.join(".cache");

            if portable.exists() {
                portable
            } else if installed.exists() {
                installed
            } else {
                dev
            }
        };

        Self {
            exe_dir,
            data_dir,
            libs_dir,
            cache_dir,
        }
    }

    pub fn setup_library_paths(&mut self) {
        const SENTINEL: &str = "_LIBS_READY";

        if env::var_os(SENTINEL).is_some() {
            #[cfg(target_os = "linux")]
            let env_var = "LD_LIBRARY_PATH";
            #[cfg(target_os = "windows")]
            let env_var = "PATH";
            if let Some(val) = env::var_os(env_var) {
                eprintln!("[setup_library_paths] {} = {:?}", env_var, val);
            }
            return;
        }

        let lib_subdirs = ["cudnn", "libcublas", "libcudart", "tensorrt", "onnxruntime"];

        let lib_paths: Vec<PathBuf> = lib_subdirs
            .iter()
            .map(|sub| self.libs_dir.join(sub))
            .collect();

        #[cfg(target_os = "linux")]
        let env_var = "LD_LIBRARY_PATH";
        #[cfg(target_os = "windows")]
        let env_var = "PATH";

        let mut new_value = env::join_paths(&lib_paths).expect("failed to join library paths");

        if let Some(existing) = env::var_os(env_var) {
            if !existing.is_empty() {
                let mut combined = OsString::from(&new_value);
                combined.push(if cfg!(target_os = "windows") {
                    ";"
                } else {
                    ":"
                });
                combined.push(&existing);
                new_value = combined;
            }
        }

        env::set_var(env_var, &new_value);

        env::set_var(SENTINEL, "1");

        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;

            let exe = env::current_exe().expect("failed to determine executable path");
            let args: Vec<String> = env::args().skip(1).collect();

            let err = std::process::Command::new(&exe).args(&args).exec();
            panic!("failed to re-exec {:?}: {}", exe, err);
        }

        #[cfg(target_os = "windows")]
        {
            let exe = env::current_exe().expect("failed to determine executable path");
            let args: Vec<String> = env::args().skip(1).collect();

            let status = std::process::Command::new(&exe)
                .args(&args)
                .status()
                .expect("failed to re-exec");

            std::process::exit(status.code().unwrap_or(1));
        }
    }
}

pub fn setup_logging() -> LogBuffer {
    let log_buf = LogBuffer::new();

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer())
        .with(BufferLayer::new(log_buf.clone()))
        .init();

    log_buf
}
