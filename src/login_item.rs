//! Open at login, through `SMAppService.mainApp` (macOS 13+).
//!
//! The service registers the running app bundle, so this only works when
//! LinkButton runs from `LinkButton.app`. A bare `cargo run` binary reports an
//! error instead of registering a login item for the build directory.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// Registers or unregisters LinkButton as a login item. Idempotent.
pub fn apply(enabled: bool) -> Result<(), String> {
    if !running_from_bundle() {
        return if enabled {
            Err("Open at login works only when LinkButton runs from LinkButton.app.".into())
        } else {
            Ok(())
        };
    }

    // SAFETY: SMAppService is thread-safe; mainAppService returns the service
    // for the current bundle.
    let service = unsafe { SMAppService::mainAppService() };
    let status = unsafe { service.status() };
    let registered = status == SMAppServiceStatus::Enabled || status == SMAppServiceStatus::RequiresApproval;

    let result = match (enabled, registered) {
        (true, false) => unsafe { service.registerAndReturnError() },
        (false, true) => unsafe { service.unregisterAndReturnError() },
        _ => Ok(()),
    };
    result.map_err(|e| {
        let message = e.localizedDescription().to_string();
        log::error!("login item update failed: {message}");
        format!("Could not change the login item: {message}")
    })?;

    if enabled && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval {
        return Err("Allow LinkButton in System Settings › General › Login Items.".into());
    }
    log::info!("open at login {}", if enabled { "on" } else { "off" });
    Ok(())
}

fn running_from_bundle() -> bool {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
        .unwrap_or(false)
}
