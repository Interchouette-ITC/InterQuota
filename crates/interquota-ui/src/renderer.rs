use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{env, ffi::OsStr};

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

impl log::Log for RendererLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Error
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }

        let message = record.args().to_string();
        eprintln!("{}: {message}", record.target());
        self.observe_backend_error(record.target());
        if should_retry(
            record.target(),
            self.startup.load(Ordering::Relaxed),
            graphics_overridden(),
        ) {
            eprintln!("GPU initialization failed; restarting InterQuota with software rendering.");
            retry_with_software();
        }
    }

    fn flush(&self) {}
}

fn should_retry(target: &str, startup: bool, graphics_overridden: bool) -> bool {
    startup && !graphics_overridden && target.starts_with("wgpu::backend::")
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
            eprintln!("Could not locate InterQuota for software rendering retry: {error}");
            std::process::exit(1);
        }
    };
    let error = Command::new(executable)
        .args(std::env::args_os().skip(1))
        .env("INTERQUOTA_SOFTWARE_RETRY", "1")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        // GPUI can also select Vulkan, which is unaffected by LIBGL_ALWAYS_SOFTWARE.
        .env("VK_LOADER_DRIVERS_SELECT", "*lvp*")
        .exec();
    eprintln!("Could not restart InterQuota with software rendering: {error}");
    std::process::exit(1);
}

pub fn init() {
    match env::var_os("INTERQUOTA_UI_NATIVE_GPU").as_deref() {
        Some(value) if value == "0" => {
            if env::var_os("INTERQUOTA_SOFTWARE_RETRY").is_none() {
                if env::var_os("WGPU_BACKEND").is_some() {
                    eprintln!(
                        "Cannot request software rendering while WGPU_BACKEND is set; unset it first."
                    );
                    std::process::exit(1);
                }
                if let Some(name) = software_conflict(
                    env::var_os("VK_LOADER_DRIVERS_SELECT").as_deref(),
                    env::var_os("LIBGL_ALWAYS_SOFTWARE").as_deref(),
                ) {
                    eprintln!(
                        "Cannot request software rendering: {name} conflicts with INTERQUOTA_UI_NATIVE_GPU=0; unset or change it."
                    );
                    std::process::exit(1);
                }
                retry_with_software();
            }
        }
        Some(value) if value == "1" => {}
        Some(_) => {
            eprintln!("INTERQUOTA_UI_NATIVE_GPU must be 0 or 1.");
            std::process::exit(1);
        }
        None => {}
    }

    if let Err(error) = log::set_logger(&LOGGER) {
        eprintln!("Could not initialize GPU error reporting: {error}");
        std::process::exit(1);
    }
    log::set_max_level(log::LevelFilter::Error);
}

pub fn startup_finished() {
    LOGGER.startup.store(false, Ordering::Relaxed);
}

pub fn retry_after_window_error() {
    if LOGGER.should_retry_window_error(graphics_overridden()) {
        eprintln!("GPU initialization failed; restarting InterQuota with software rendering.");
        retry_with_software();
    }
}

#[cfg(test)]
mod tests {
    use super::{RendererLogger, should_retry, software_conflict};
    use std::ffi::OsStr;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn retries_wgpu_backend_errors_once_during_startup() {
        assert!(should_retry("wgpu::backend::wgpu_core", true, false));
        assert!(!should_retry("wgpu::backend::wgpu_core", true, true));
        assert!(!should_retry("wgpu::backend::wgpu_core", false, false));
    }

    #[test]
    fn does_not_retry_unrelated_errors() {
        assert!(!should_retry("other", true, false));
        assert!(!should_retry("wgpu_hal::vulkan::instance", true, false));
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
        log::Log::log(
            &logger,
            &log::Record::builder()
                .level(log::Level::Error)
                .target("wgpu_hal::vulkan::instance")
                .args(format_args!("enumerate_adapters failed"))
                .build(),
        );
        assert!(!should_retry("wgpu_hal::vulkan::instance", true, false));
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
