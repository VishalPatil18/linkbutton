//! Accessibility permission: needed for the active event tap and for posting
//! synthetic keystrokes.

use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

/// Whether the process is trusted for Accessibility. Never prompts.
pub fn is_trusted() -> bool {
    // SAFETY: plain query with no arguments.
    unsafe { AXIsProcessTrusted() }
}

/// Asks macOS to show its "allow Accessibility" prompt (once per app identity).
/// Returns the current trust state.
pub fn request() -> bool {
    // SAFETY: `kAXTrustedCheckOptionPrompt` is a valid static CFString from
    // ApplicationServices, wrapped under the get rule (not owned).
    unsafe {
        let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
        let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
        AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef())
    }
}

/// Opens System Settings → Privacy & Security → Accessibility.
pub fn open_settings() {
    let url = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
    if let Err(e) = std::process::Command::new("open").arg(url).spawn() {
        log::error!("cannot open System Settings: {e}");
    }
}
