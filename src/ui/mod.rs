//! GPUI settings window.

mod settings;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, px, size};
use gpui_component::Root;

/// Tracks the open settings window, if any.
#[derive(Default)]
pub struct SettingsWindow(Option<WindowHandle<Root>>);
impl gpui::Global for SettingsWindow {}

/// Pins the app to the light (Aqua) appearance, since the UI is light only.
pub fn force_light_appearance() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSApplication};
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: NSAppearanceNameAqua is a static AppKit string constant.
    let aqua = unsafe { NSAppearance::appearanceNamed(NSAppearanceNameAqua) };
    app.setAppearance(aqua.as_deref());
}

/// Opens the settings window, or brings the existing one to the front.
pub fn open_settings(cx: &mut App) {
    cx.activate(true);
    if let Some(handle) = cx.try_global::<SettingsWindow>().and_then(|w| w.0)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }

    let bounds = Bounds::centered(None, size(px(780.), px(700.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("LinkButton Settings".into()),
            appears_transparent: true,
            traffic_light_position: Some(gpui::point(px(16.), px(18.))),
        }),
        focus: true,
        show: true,
        ..Default::default()
    };
    let task = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| settings::SettingsView::new(window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            log::info!("settings window opened");
            cx.update(|cx| cx.set_global(SettingsWindow(Some(handle))))
        }
        Err(e) => log::error!("cannot open settings window: {e:#}"),
    })
    .detach();
}
