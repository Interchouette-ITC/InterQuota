use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{env, ffi::OsStr, fs, path::PathBuf};

const GRAPHICS_OVERRIDES: &[&str] = &[
    "INTERQUOTA_UI_NATIVE_GPU",
    "INTERQUOTA_SOFTWARE_RETRY",
    "DRI_PRIME",
    "GALLIUM_DRIVER",
    "LIBGL_ALWAYS_SOFTWARE",
    "MESA_LOADER_DRIVER_OVERRIDE",
    "MESA_VK_DEVICE_SELECT",
    "VK_ADD_DRIVER_FILES",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_LOADER_DRIVERS_DISABLE",
    "VK_LOADER_DRIVERS_SELECT",
    "WGPU_ADAPTER_NAME",
    "WGPU_BACKEND",
    "ZED_DEVICE_ID",
];

static LOGGER: RendererLogger = RendererLogger {
    startup: AtomicBool::new(true),
    backend_error_during_startup: AtomicBool::new(false),
};

struct RendererLogger {
    startup: AtomicBool,
    backend_error_during_startup: AtomicBool,
}

impl RendererLogger {
    fn observe_backend_error(&self, target: &str) {
        if self.startup.load(Ordering::Relaxed) && is_backend_target(target) {
            self.backend_error_during_startup
                .store(true, Ordering::Relaxed);
        }
    }

    fn should_retry_window_error(&self, graphics_overridden: bool) -> bool {
        !graphics_overridden
            && self.startup.load(Ordering::Relaxed)
            && self.backend_error_during_startup.load(Ordering::Relaxed)
    }
}

/// Records a `wgpu` backend/startup error and may restart with software rendering.
///
/// When startup is still in progress and graphics were not overridden, matching
/// backend or shader-translation failures re-exec the process with software
/// rendering enabled.
pub fn backend_error(target: &str, message: &str) {
    LOGGER.observe_backend_error(target);
    if should_retry(
        target,
        message,
        LOGGER.startup.load(Ordering::Relaxed),
        graphics_overridden(),
    ) {
        tracing::error!("GPU initialization failed; restarting InterQuota with software rendering");
        retry_with_software();
    }
}

fn should_retry(target: &str, message: &str, startup: bool, graphics_overridden: bool) -> bool {
    startup
        && !graphics_overridden
        && (target.starts_with("wgpu::backend::") || is_shader_translation_error(target, message))
}

// The selected adapter cannot compile GPUI's shaders (e.g. GL drivers without vertex
// storage buffers), so every pipeline using them is invalid and no frame can render.
fn is_shader_translation_error(target: &str, message: &str) -> bool {
    target.starts_with("wgpu_core::device") && message.starts_with("Shader translation error")
}

fn is_backend_target(target: &str) -> bool {
    target == "wgpu_hal"
        || target.starts_with("wgpu_hal::")
        || target == "wgpu_core"
        || target.starts_with("wgpu_core::")
        || target.starts_with("wgpu::backend::")
}

fn graphics_overridden() -> bool {
    GRAPHICS_OVERRIDES
        .iter()
        .any(|name| std::env::var_os(name).is_some())
}

fn software_conflict(
    vulkan_filter: Option<&OsStr>,
    software_gl: Option<&OsStr>,
) -> Option<&'static str> {
    if vulkan_filter.is_some_and(|value| !value.eq_ignore_ascii_case(OsStr::new("*lvp*"))) {
        return Some("VK_LOADER_DRIVERS_SELECT");
    }
    if software_gl.is_some_and(|value| value != "1" && value != "true") {
        return Some("LIBGL_ALWAYS_SOFTWARE");
    }
    None
}

fn retry_with_software() {
    let executable = match std::env::current_exe() {
        Ok(executable) => executable,
        Err(error) => {
            tracing::error!(%error, "Could not locate InterQuota for software rendering retry");
            std::process::exit(1);
        }
    };
    let mut command = Command::new(executable);
    command
        .args(std::env::args_os().skip(1))
        .env("INTERQUOTA_SOFTWARE_RETRY", "1")
        .env("LIBGL_ALWAYS_SOFTWARE", "1");
    // GPUI can also select Vulkan, which is unaffected by LIBGL_ALWAYS_SOFTWARE.
    // Loading only the lavapipe manifest avoids a loader warning for every other driver.
    match lavapipe_manifest(&vulkan_manifest_dirs()) {
        Some(manifest) => command
            .env("VK_DRIVER_FILES", &manifest)
            .env("VK_ICD_FILENAMES", &manifest),
        None => command.env("VK_LOADER_DRIVERS_SELECT", "*lvp*"),
    };
    let error = command.exec();
    tracing::error!(%error, "Could not restart InterQuota with software rendering");
    std::process::exit(1);
}

/// The Vulkan loader's driver manifest directories, in its search order.
fn vulkan_manifest_dirs() -> Vec<PathBuf> {
    let list = |name: &str, default: &str| {
        let value = env::var_os(name).filter(|value| !value.is_empty());
        env::split_paths(&value.unwrap_or_else(|| default.into())).collect::<Vec<_>>()
    };
    let home = env::var_os("HOME").map(PathBuf::from);
    let config_home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".config")));
    let data_home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".local/share")));
    config_home
        .into_iter()
        .chain(list("XDG_CONFIG_DIRS", "/etc/xdg"))
        .chain([PathBuf::from("/etc")])
        .chain(data_home)
        .chain(list("XDG_DATA_DIRS", "/usr/local/share:/usr/share"))
        .map(|dir| dir.join("vulkan/icd.d"))
        .collect()
}

fn lavapipe_manifest(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().find_map(|dir| {
        let mut manifests: Vec<_> = fs::read_dir(dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| name.starts_with("lvp_icd"))
                    && path
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
            })
            .collect();
        manifests.sort();
        manifests.into_iter().next()
    })
}

/// Initializes the `GPUI` renderer with software fallback.
pub fn init() {
    // The first attempt logged its failure before restarting, outside this run's log history.
    if env::var_os("INTERQUOTA_SOFTWARE_RETRY").is_some() {
        if env::var_os("INTERQUOTA_UI_NATIVE_GPU").as_deref() == Some(OsStr::new("0")) {
            tracing::info!("Using software rendering as requested");
        } else {
            tracing::warn!("Using software rendering because the GPU could not render InterQuota");
        }
    }
    match env::var_os("INTERQUOTA_UI_NATIVE_GPU").as_deref() {
        Some(value) if value == "0" => {
            if env::var_os("INTERQUOTA_SOFTWARE_RETRY").is_none() {
                if env::var_os("WGPU_BACKEND").is_some() {
                    tracing::error!(
                        "Cannot request software rendering while WGPU_BACKEND is set; unset it first."
                    );
                    std::process::exit(1);
                }
                if let Some(name) = software_conflict(
                    env::var_os("VK_LOADER_DRIVERS_SELECT").as_deref(),
                    env::var_os("LIBGL_ALWAYS_SOFTWARE").as_deref(),
                ) {
                    tracing::error!(
                        setting = name,
                        "Software rendering conflicts with a graphics override; unset or change it"
                    );
                    std::process::exit(1);
                }
                retry_with_software();
            }
        }
        Some(value) if value == "1" => {}
        Some(_) => {
            tracing::error!("INTERQUOTA_UI_NATIVE_GPU must be 0 or 1");
            std::process::exit(1);
        }
        None => {}
    }
}

/// Marks renderer startup complete.
pub fn startup_finished() {
    LOGGER.startup.store(false, Ordering::Relaxed);
}

/// Retries renderer init after a window error.
pub fn retry_after_window_error() {
    if LOGGER.should_retry_window_error(graphics_overridden()) {
        tracing::error!("GPU initialization failed; restarting InterQuota with software rendering");
        retry_with_software();
    }
}

#[cfg(test)]
mod tests {
    use super::{RendererLogger, lavapipe_manifest, should_retry, software_conflict};
    use std::ffi::OsStr;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn retries_wgpu_backend_errors_once_during_startup() {
        assert!(should_retry("wgpu::backend::wgpu_core", "", true, false));
        assert!(!should_retry("wgpu::backend::wgpu_core", "", true, true));
        assert!(!should_retry("wgpu::backend::wgpu_core", "", false, false));
    }

    #[test]
    fn retries_shader_translation_errors_during_startup() {
        let target = "wgpu_core::device::resource";
        let message = "Shader translation error for stage ShaderStages(VERTEX | FRAGMENT): \
                       error: Too many vertex shader storage blocks (1/0)";
        assert!(should_retry(target, message, true, false));
        assert!(!should_retry(target, message, true, true));
        assert!(!should_retry(target, message, false, false));
        assert!(!should_retry(target, "Please report it", true, false));
    }

    #[test]
    fn finds_the_first_lavapipe_manifest_in_search_order() {
        let root = std::env::temp_dir().join(format!("interquota-icd-{}", std::process::id()));
        let (user, system) = (root.join("user"), root.join("system"));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(user.join("radeon_icd.json"), "").unwrap();
        std::fs::write(system.join("lvp_icd.x86_64.json"), "").unwrap();
        let dirs = [root.join("missing"), user, system.clone()];
        assert_eq!(
            lavapipe_manifest(&dirs),
            Some(system.join("lvp_icd.x86_64.json"))
        );
        assert_eq!(lavapipe_manifest(&dirs[..2]), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn does_not_retry_unrelated_errors() {
        assert!(!should_retry("other", "", true, false));
        assert!(!should_retry("wgpu_hal::vulkan::instance", "", true, false));
    }

    #[test]
    fn respects_explicit_software_settings() {
        assert_eq!(
            software_conflict(Some(OsStr::new("*LVP*")), Some(OsStr::new("true"))),
            None
        );
        assert_eq!(
            software_conflict(Some(OsStr::new("*lvp*")), Some(OsStr::new("1"))),
            None
        );
        assert_eq!(
            software_conflict(Some(OsStr::new("other-driver")), None),
            Some("VK_LOADER_DRIVERS_SELECT")
        );
        assert_eq!(
            software_conflict(None, Some(OsStr::new("0"))),
            Some("LIBGL_ALWAYS_SOFTWARE")
        );
    }

    #[test]
    fn retries_backend_error_only_if_window_open_fails() {
        let logger = RendererLogger {
            startup: AtomicBool::new(true),
            backend_error_during_startup: AtomicBool::new(false),
        };
        logger.observe_backend_error("other");
        assert!(!logger.should_retry_window_error(false));
        logger.observe_backend_error("wgpu_hal::vulkan::instance");
        assert!(!should_retry("wgpu_hal::vulkan::instance", "", true, false));
        assert!(logger.should_retry_window_error(false));
        assert!(!logger.should_retry_window_error(true));
        logger.startup.store(false, Ordering::Relaxed);
        assert!(!logger.should_retry_window_error(false));
    }

    #[test]
    fn records_wgpu_core_startup_errors() {
        let logger = RendererLogger {
            startup: AtomicBool::new(true),
            backend_error_during_startup: AtomicBool::new(false),
        };
        logger.observe_backend_error("wgpu_core::instance");
        assert!(logger.should_retry_window_error(false));
    }
}
