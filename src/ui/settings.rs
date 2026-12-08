//! The settings window: snippet list, snippet editor with shortcut recorder and
//! test area, and general preferences.

use std::time::Duration;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    ActiveTheme, Disableable, Icon, IconName, Selectable, Sizable,
    button::{Button, ButtonGroup, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    kbd::Kbd,
    scroll::ScrollableElement,
    switch::Switch,
    v_flex,
};

use crate::app::{AppEvent, AppModel};
use crate::config::InsertMode;
use crate::conflicts::{self, Severity};
use crate::permissions;

/// Which page the right-hand pane shows.
#[derive(Clone, PartialEq)]
enum Page {
    Snippet(String),
    General,
}

pub struct SettingsView {
    model: Entity<AppModel>,
    page: Page,
    label_input: Entity<InputState>,
    text_input: Entity<TextareaState>,
    test_input: Entity<TextareaState>,
    /// True while the shortcut recorder is listening.
    recording: bool,
    /// Snippet whose shortcut fired while this window was open.
    last_fired: Option<String>,
    /// Suppresses write-back while inputs are filled programmatically.
    loading_inputs: bool,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = AppModel::global(cx);
        let label_input = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. LinkedIn"));
        let text_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 6)
                .placeholder("The text this shortcut types")
        });
        let test_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 4)
                .placeholder("Click here, then press the shortcut")
        });

        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&model, Self::on_app_event),
            cx.subscribe_in(&label_input, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) && !this.loading_inputs {
                    let value = state.read(cx).value().to_string();
                    this.edit_selected(cx, move |s| s.label = value);
                }
            }),
            cx.subscribe_in(&text_input, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) && !this.loading_inputs {
                    let value = state.read(cx).value().to_string();
                    this.edit_selected(cx, move |s| s.text = value);
                }
            }),
        ];

        let first = model.read(cx).config.snippets.first().map(|s| s.id.clone());
        let mut view = Self {
            model,
            page: Page::General,
            label_input,
            text_input,
            test_input,
            recording: false,
            last_fired: None,
            loading_inputs: false,
            _subscriptions: subscriptions,
        };
        if let Some(id) = first {
            view.select(Page::Snippet(id), window, cx);
        }
        view
    }

    fn on_app_event(&mut self, _: Entity<AppModel>, event: &AppEvent, cx: &mut Context<Self>) {
        match event {
            AppEvent::Fired(id) => {
                self.last_fired = Some(id.clone());
                cx.notify();
            }
            AppEvent::Recorded(shortcut) => {
                self.recording = false;
                let shortcut = *shortcut;
                self.edit_selected(cx, move |s| s.shortcut = Some(shortcut));
            }
            AppEvent::RecordCancelled => {
                self.recording = false;
                cx.notify();
            }
        }
    }

    fn selected_id(&self) -> Option<&str> {
        match &self.page {
            Page::Snippet(id) => Some(id),
            Page::General => None,
        }
    }

    fn edit_selected(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut crate::config::Snippet)) {
        if let Some(id) = self.selected_id().map(str::to_owned) {
            self.model.update(cx, |m, cx| m.update_snippet(&id, cx, f));
        }
    }

    fn select(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        self.last_fired = None;
        if let Page::Snippet(id) = &page {
            let snippet = self.model.read(cx).config.snippet(id).cloned();
            if let Some(snippet) = snippet {
                self.loading_inputs = true;
                self.label_input
                    .update(cx, |s, cx| s.set_value(snippet.label, window, cx));
                self.text_input
                    .update(cx, |s, cx| s.set_value(snippet.text, window, cx));
                self.test_input.update(cx, |s, cx| s.set_value("", window, cx));
                self.loading_inputs = false;
            }
        }
        self.page = page;
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording {
            self.recording = false;
            self.model.update(cx, |m, _| m.cancel_recording());
        }
    }

    fn add_snippet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.model.update(cx, |m, cx| m.add_snippet(cx));
        self.select(Page::Snippet(id), window, cx);
        self.label_input.update(cx, |s, cx| s.focus(window, cx));
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_id().map(str::to_owned) else {
            return;
        };
        self.model.update(cx, |m, cx| m.delete_snippet(&id, cx));
        let next = self.model.read(cx).config.snippets.first().map(|s| s.id.clone());
        self.select(next.map_or(Page::General, Page::Snippet), window, cx);
    }

    /// Focuses the test box and types the snippet into it, end to end.
    fn run_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_id().map(str::to_owned) else {
            return;
        };
        self.test_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.model.update(cx, |m, cx| {
            m.insert_snippet_after(&id, Duration::from_millis(150), cx)
        });
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .child(self.render_sidebar(cx))
            .child(
                v_flex()
                    .id("content")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(560.))
                            .px_8()
                            .pt(px(40.))
                            .pb_8()
                            .gap_6()
                            .children(self.render_status_banner(cx))
                            .child(match self.page.clone() {
                                Page::Snippet(id) => self.render_snippet_page(&id, cx),
                                Page::General => self.render_general_page(cx),
                            }),
                    ),
            )
    }
}

// Sidebar
impl SettingsView {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let model = self.model.read(cx);
        let paused = model.config.paused;
        let rows: Vec<AnyElement> = model
            .config
            .snippets
            .iter()
            .map(|s| {
                let selected = self.page == Page::Snippet(s.id.clone());
                let id = s.id.clone();
                let label = if s.label.trim().is_empty() {
                    "Untitled".to_string()
                } else {
                    s.label.clone()
                };
                let shortcut = s.shortcut.map(|sc| sc.display());
                let problem = s
                    .shortcut
                    .and_then(|sc| conflicts::worst(&conflicts::check(&sc, &s.id, &model.config.snippets)))
                    .and_then(|severity| match severity {
                        Severity::Error => Some((IconName::CircleX, theme.danger)),
                        Severity::Warning => Some((IconName::TriangleAlert, theme.warning)),
                        Severity::Info => None,
                    });
                nav_row(
                    SharedString::from(format!("snippet-{}", s.id)),
                    selected,
                    theme.list_active,
                    theme.list_hover,
                )
                .child(div().flex_1().min_w_0().truncate().child(label))
                .children(problem.map(|(icon, color)| Icon::new(icon).xsmall().text_color(color)))
                .child(match shortcut {
                    Some(text) => div().text_xs().text_color(theme.muted_foreground).child(text),
                    None => div()
                        .text_xs()
                        .italic()
                        .text_color(theme.muted_foreground)
                        .child("No shortcut"),
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.select(Page::Snippet(id.clone()), window, cx)
                    }),
                )
                .into_any_element()
            })
            .collect();

        v_flex()
            .w(px(232.))
            .h_full()
            .flex_none()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(
                h_flex()
                    .px_4()
                    .pt(px(52.))
                    .pb_3()
                    .gap_2()
                    .child(div().size_2().rounded_full().bg(if paused {
                        theme.muted_foreground
                    } else {
                        theme.success
                    }))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("LinkButton"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if paused { "Paused" } else { "Active" }),
                    ),
            )
            .child(section_label("Snippets", theme.muted_foreground).px_4())
            .child(
                v_flex()
                    .id("snippet-list")
                    .flex_1()
                    .px_2()
                    .gap_px()
                    .overflow_y_scrollbar()
                    .children(rows),
            )
            .child(
                v_flex()
                    .p_2()
                    .gap_1()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        nav_row("add-snippet", false, theme.list_active, theme.list_hover)
                            .child(
                                Icon::new(IconName::Plus)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(div().flex_1().child("New snippet"))
                            .on_click(cx.listener(|this, _, window, cx| this.add_snippet(window, cx))),
                    )
                    .child(
                        nav_row(
                            "general",
                            self.page == Page::General,
                            theme.list_active,
                            theme.list_hover,
                        )
                        .child(
                            Icon::new(IconName::Inspector)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .child(div().flex_1().child("General"))
                        .on_click(cx.listener(|this, _, window, cx| this.select(Page::General, window, cx))),
                    ),
            )
    }

    fn render_status_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let model = self.model.read(cx);
        let (tone, title, body, action): (Hsla, &str, &str, bool) = if !model.trusted {
            (
                theme.warning,
                "Accessibility access needed",
                "LinkButton needs Accessibility access to see your shortcuts and type text. \
                 Turn on LinkButton in System Settings › Privacy & Security › Accessibility. \
                 Shortcuts start working as soon as you do.",
                true,
            )
        } else if !model.tap_running {
            (
                theme.danger,
                "Shortcuts are not running",
                "The shortcut listener could not start. Quit and reopen LinkButton.",
                false,
            )
        } else {
            return None;
        };
        Some(
            v_flex()
                .gap_2()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(tone.opacity(0.45))
                .bg(tone.opacity(0.08))
                .child(
                    h_flex()
                        .gap_2()
                        .child(Icon::new(IconName::TriangleAlert).text_color(tone))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title)),
                )
                .child(div().text_color(theme.muted_foreground).child(body))
                .when(action, |el| {
                    el.child(
                        h_flex().child(
                            Button::new("open-ax")
                                .small()
                                .label("Open Accessibility Settings")
                                .on_click(|_, _, _| permissions::open_settings()),
                        ),
                    )
                })
                .into_any_element(),
        )
    }
}

// Snippet page
impl SettingsView {
    fn render_snippet_page(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        let Some(snippet) = model.config.snippet(id).cloned() else {
            return div().child("This snippet no longer exists.").into_any_element();
        };
        let found = snippet
            .shortcut
            .map(|sc| conflicts::check(&sc, &snippet.id, &model.config.snippets))
            .unwrap_or_default();
        let paused = model.config.paused;
        let fired = self.last_fired.as_deref() == Some(id);

        v_flex()
            .gap_6()
            .child(
                h_flex()
                    .justify_between()
                    .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(
                        if snippet.label.trim().is_empty() {
                            "Untitled snippet".to_string()
                        } else {
                            snippet.label.clone()
                        },
                    ))
                    .child(
                        Button::new("delete-snippet")
                            .ghost()
                            .small()
                            .icon(IconName::Delete)
                            .label("Delete")
                            .on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx))),
                    ),
            )
            .child(field(
                "Name",
                None,
                Input::new(&self.label_input).into_any_element(),
                &theme,
            ))
            .child(field(
                "Text",
                Some("Typed exactly as written. Line breaks are kept."),
                Textarea::new(&self.text_input).into_any_element(),
                &theme,
            ))
            .child(field(
                "Shortcut",
                None,
                self.render_shortcut_row(snippet.shortcut, cx).into_any_element(),
                &theme,
            ))
            .children((!found.is_empty()).then(|| render_conflicts(&found, &theme)))
            .child(div().h_px().bg(theme.border))
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Try it"),
                            )
                            .child(
                                div().text_color(theme.muted_foreground).child(
                                    match (snippet.shortcut, paused) {
                                        (_, true) => {
                                            "Shortcuts are paused. Turn them back on to test the shortcut."
                                                .to_string()
                                        }
                                        (Some(sc), false) => format!(
                                            "Click the box and press {}, or use the button to type the text.",
                                            sc.display()
                                        ),
                                        (None, false) => {
                                            "Record a shortcut, or use the button to type the text."
                                                .to_string()
                                        }
                                    },
                                ),
                            ),
                    )
                    .child(Textarea::new(&self.test_input))
                    .child(
                        h_flex()
                            .gap_3()
                            .child(
                                Button::new("test-insert")
                                    .outline()
                                    .small()
                                    .label("Type it into the box")
                                    .disabled(snippet.text.is_empty())
                                    .on_click(cx.listener(|this, _, window, cx| this.run_test(window, cx))),
                            )
                            .when(fired, |el| {
                                el.child(
                                    h_flex()
                                        .gap_1p5()
                                        .text_color(theme.success)
                                        .child(Icon::new(IconName::CircleCheck).small())
                                        .child("Shortcut works"),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_shortcut_row(
        &self,
        shortcut: Option<crate::shortcut::Shortcut>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let display: AnyElement = if self.recording {
            div()
                .text_color(theme.primary)
                .child("Press the new shortcut… (Esc to cancel)")
                .into_any_element()
        } else {
            match shortcut {
                Some(sc) => h_flex()
                    .gap_1()
                    .children(sc.display().split(' ').map(|key| Kbd::label(key.to_string())))
                    .into_any_element(),
                None => div()
                    .text_color(theme.muted_foreground)
                    .child("No shortcut")
                    .into_any_element(),
            }
        };

        h_flex()
            .gap_3()
            .min_h(px(32.))
            .child(div().flex_1().child(display))
            .child(if self.recording {
                Button::new("record")
                    .small()
                    .outline()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, _, cx| this.stop_recording(cx)))
            } else {
                Button::new("record")
                    .small()
                    .primary()
                    .label(if shortcut.is_some() { "Change" } else { "Record" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.recording = true;
                        this.model.update(cx, |m, _| m.start_recording());
                        cx.notify();
                    }))
            })
            .when(shortcut.is_some() && !self.recording, |el| {
                el.child(
                    Button::new("clear-shortcut")
                        .small()
                        .ghost()
                        .label("Remove")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.edit_selected(cx, |s| s.shortcut = None)),
                        ),
                )
            })
    }
}

// General page
impl SettingsView {
    fn render_general_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        let config = &model.config;
        let mode_index = InsertMode::ALL
            .iter()
            .position(|m| *m == config.insert_mode)
            .unwrap_or(0);
        let path = model.config_path().display().to_string();

        v_flex()
            .gap_6()
            .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("General"))
            .child(setting_row(
                "Shortcuts on",
                "Turn off to let every shortcut reach the app you are using.",
                Switch::new("shortcuts-on")
                    .checked(!config.paused)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        let paused = !*on;
                        this.model.update(cx, |m, cx| m.set_paused(paused, cx));
                        crate::tray::set_paused(paused, cx);
                    }))
                    .into_any_element(),
                &theme,
            ))
            .child(setting_row(
                "Open at login",
                "Start LinkButton in the menu bar when you log in.",
                Switch::new("login")
                    .checked(config.launch_at_login)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        let on = *on;
                        this.model.update(cx, |m, cx| m.set_launch_at_login(on, cx));
                    }))
                    .into_any_element(),
                &theme,
            ))
            .children(model.login_item_error.as_ref().map(|e| error_text(e, &theme)))
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child("How text is inserted"),
                    )
                    .child(
                        ButtonGroup::new("insert-mode")
                            .small()
                            .outline()
                            .children(InsertMode::ALL.iter().enumerate().map(|(i, mode)| {
                                Button::new(("mode", i))
                                    .label(mode.label())
                                    .selected(i == mode_index)
                            }))
                            .on_click(cx.listener(|this, selected: &Vec<usize>, _, cx| {
                                if let Some(mode) = selected.first().and_then(|i| InsertMode::ALL.get(*i)) {
                                    let mode = *mode;
                                    this.model.update(cx, |m, cx| m.set_insert_mode(mode, cx));
                                }
                            })),
                    )
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(config.insert_mode.description()),
                    ),
            )
            .child(div().h_px().bg(theme.border))
            .child(
                v_flex()
                    .gap_2()
                    .child(div().font_weight(FontWeight::MEDIUM).child("Default snippets"))
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child("Adds back any of the built-in snippets you deleted. Your edits stay."),
                    )
                    .child(
                        h_flex().child(
                            Button::new("restore")
                                .small()
                                .outline()
                                .icon(IconName::Undo)
                                .label("Restore defaults")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.update(cx, |m, cx| m.restore_defaults(cx))
                                })),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("Settings file: {path}"))
                    .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
            )
            .children(model.save_error.as_ref().map(|e| error_text(e, &theme)))
            .into_any_element()
    }
}

fn nav_row(
    id: impl Into<gpui::ElementId>,
    selected: bool,
    active: Hsla,
    hover: Hsla,
) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .gap_2()
        .px_2()
        .py_1p5()
        .rounded_md()
        .cursor_pointer()
        .when(selected, |el| el.bg(active))
        .when(!selected, |el| el.hover(|s| s.bg(hover)))
}

fn section_label(text: &'static str, color: Hsla) -> gpui::Div {
    div()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(text)
}

fn field(
    label: &'static str,
    hint: Option<&'static str>,
    control: AnyElement,
    theme: &gpui_component::Theme,
) -> gpui::Div {
    v_flex()
        .gap_1p5()
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .child(control)
        .children(hint.map(|h| div().text_xs().text_color(theme.muted_foreground).child(h)))
}

fn setting_row(
    title: &'static str,
    description: &'static str,
    control: AnyElement,
    theme: &gpui_component::Theme,
) -> gpui::Div {
    h_flex()
        .gap_4()
        .justify_between()
        .child(
            v_flex()
                .gap_0p5()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_color(theme.muted_foreground).child(description)),
        )
        .child(control)
}

fn error_text(message: &str, theme: &gpui_component::Theme) -> AnyElement {
    div()
        .text_color(theme.danger)
        .child(message.to_string())
        .into_any_element()
}

fn render_conflicts(found: &[conflicts::Conflict], theme: &gpui_component::Theme) -> AnyElement {
    v_flex()
        .gap_2()
        .children(found.iter().map(|c| {
            let (icon, color) = match c.severity {
                Severity::Error => (IconName::CircleX, theme.danger),
                Severity::Warning => (IconName::TriangleAlert, theme.warning),
                Severity::Info => (IconName::Info, theme.muted_foreground),
            };
            h_flex()
                .gap_2()
                .items_start()
                .child(Icon::new(icon).small().text_color(color).mt_0p5())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(theme.foreground)
                        .child(c.message.clone()),
                )
        }))
        .into_any_element()
}
