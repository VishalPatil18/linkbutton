//! GPUI settings window.

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, Render, Styled, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, px, size,
};
use gpui_component::Root;

/// Tracks the open settings window, if any.
#[derive(Default)]
pub struct SettingsWindow(Option<WindowHandle<Root>>);
impl gpui::Global for SettingsWindow {}

/// Opens the settings window, or brings the existing one to the front.
pub fn open_settings(cx: &mut App) {
    cx.activate(true);
    if let Some(handle) = cx.try_global::<SettingsWindow>().and_then(|w| w.0)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }

    let bounds = Bounds::centered(None, size(px(760.), px(620.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("LinkButton Settings".into()),
            ..Default::default()
        }),
        focus: true,
        show: true,
        ..Default::default()
    };
    let task = cx.open_window(options, |window, cx| {
        let view = cx.new(|_| SettingsView);
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => cx.update(|cx| cx.set_global(SettingsWindow(Some(handle)))),
        Err(e) => log::error!("cannot open settings window: {e:#}"),
    })
    .detach();
}

struct SettingsView;

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_6().child("LinkButton settings")
    }
}
