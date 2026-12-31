//! Desktop settings and application information.
use super::{
    icon_motion::{self, Spot},
    ui,
};
use crate::{
    layout::Layout,
    state::{SettingsSection, State},
};
use rune::{Anim, Curve, Easing, El, Transition, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Keybind, Kit};

mod controls;
mod data;
mod guide;
use controls::{analysis, preferences};
use data::{about, storage};
use guide::shortcuts;

pub fn dialog(s: &State, k: &Kit, size: [f32; 2], layers: &mut Vec<El>) {
    let compact = size[0] < 840. || size[1] < 620.;
    let width = if compact {
        size[0]
    } else {
        (size[0] - 96.).min(984.)
    };
    let height = if compact {
        size[1]
    } else {
        (size[1] - 88.).min(740.)
    };
    let radius = if compact {
        0.
    } else {
        engineroom_ui::RADIUS_SURFACE
    };
    let mut popups = Vec::new();
    let panel = view(
        s,
        k,
        Layout::new([width, height]),
        size[0] >= 896.,
        &mut popups,
    )
    .size(width, height)
    .fill(k.c.page)
    .radius(radius)
    .clip_rounded(radius)
    .border(1., k.c.border_base);
    rune_kit::headless::Dialog::new("settings")
        .open(true)
        .modal(true)
        .click_outside(false)
        .focus_return(if s.sidebar.is_open() {
            "settings-nav"
        } else {
            "rail-settings"
        })
        .label("Configurações")
        .scrim(rune::el().backdrop_blur(5.).fill(k.c.scrim))
        .layer_box(col().center())
        .content(panel)
        .on_close(|s: &mut State| {
            if s.storage.confirm_clear_history {
                s.cancel_clear_history();
            } else if s.section == SettingsSection::Shortcuts && !s.shortcut_filter.text.is_empty()
            {
                s.shortcut_filter.replace_text("");
            } else {
                s.navigate(s.previous_page);
            }
        })
        .build(layers);
    layers.extend(popups);
}

fn view(s: &State, k: &Kit, layout: Layout, wide: bool, layers: &mut Vec<El>) -> El {
    let sections = [
        (SettingsSection::Preferences, "Preferências"),
        (SettingsSection::Analysis, "Análise"),
        (SettingsSection::Shortcuts, "Atalhos"),
        (SettingsSection::Storage, "Dados"),
        (SettingsSection::About, "Sobre"),
    ];
    let selected = sections
        .iter()
        .position(|(section, _)| *section == s.section)
        .unwrap_or(0);
    let choose = |s: &mut State, section| {
        s.review.select_open = false;
        s.cancel_clear_history();
        s.show_settings(section);
    };
    let spots = [
        Spot::Preferences,
        Spot::Analysis,
        Spot::Shortcuts,
        Spot::Data,
        Spot::About,
    ];
    // Keep the same focus group and item keys as the tabs change orientation.
    let mut nav = if wide {
        col().w(208.).h_full().padding(12.).fill(k.c.bg_base).child(
            ui::label("EngineRoom", 14., k.c.text_base)
                .key("settings-brand")
                .px(10.)
                .py(12.),
        )
    } else {
        row()
            .w_full()
            .px(((layout.width - 680.) / 2.).max(16.))
            .py(8.)
    }
    .gap(4.)
    .key("settings-tabs")
    .label("Seção de configurações")
    .focus_group();
    for (i, (section, title)) in sections.into_iter().enumerate() {
        let item = if wide {
            let item = rune_kit::shell::SidebarRow::new(title)
                .avatar(icon_motion::nav(
                    s,
                    spots[i],
                    i == selected,
                    k.text_size(16.),
                    k,
                ))
                .selected(i == selected)
                .height(36.)
                .on_select(move |s: &mut State, tx| {
                    choose(s, section);
                    tx.focus(format!("settings-tabs/segment{i}"), true);
                })
                .build(k);
            icon_motion::feedback(s, item, spots[i])
        } else {
            Button::new(title)
                .variant(if i == selected {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Large)
                .build(k)
                .grow(1.)
                .a11y_selected(i == selected)
                .on_press(move |s: &mut State| choose(s, section))
        };
        let item = if i == selected {
            item.autofocus()
        } else {
            item
        };
        nav = nav.child(
            item.key(format!("settings-tabs/segment{i}"))
                .focus_selected(i == selected)
                .on_key(
                    move |s: &mut State, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                        let next = match key.key {
                            rune::Key::Up | rune::Key::Left => {
                                (i + sections.len() - 1) % sections.len()
                            }
                            rune::Key::Down | rune::Key::Right => (i + 1) % sections.len(),
                            rune::Key::Home => 0,
                            rune::Key::End => sections.len() - 1,
                            _ => return false,
                        };
                        if next != i {
                            choose(s, sections[next].0);
                            tx.focus(format!("settings-tabs/segment{next}"), true);
                        }
                        true
                    },
                ),
        );
    }
    let content = match s.section {
        SettingsSection::Preferences => preferences(s, k).key("settings-preferences"),
        SettingsSection::Analysis => analysis(s, k, layers).key("settings-analysis"),
        SettingsSection::Shortcuts => shortcuts(s, k).key("settings-shortcuts"),
        SettingsSection::Storage => storage(s, k).key("settings-storage"),
        SettingsSection::About => about(s, k).key("settings-about"),
    }
    // The tab's highlight already travels; what it names only fades, and the
    // former section leaves at once so two texts are never read at once.
    .transition(Transition::opacity())
    .transition_motion(Curve::tween(0.16, Easing::ENTER), Anim::INSTANT);
    let close = ui::icon_feedback(
        rune_kit::IconButton::new(&super::icons::CLOSE)
            .label("Fechar configurações")
            .help("Fechar configurações (Esc)")
            .variant(rune_kit::IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Large)
            .build(k),
        k,
    )
    .key("settings-close")
    .on_press(|s: &mut State| {
        s.review.select_open = false;
        s.cancel_clear_history();
        s.navigate(s.previous_page);
    });
    let header = ui::bar_with(
        row()
            .gap(10.)
            .center_y()
            .child(ui::label("Configurações", 13., k.c.text_muted))
            .child(ui::label("/", 13., k.c.text_muted).a11y_hidden())
            .child(ui::label(sections[selected].1, 14., k.c.text_base).key("bar-title")),
        Some(close),
    );
    let body = ui::page(
        "settings-page",
        col()
            .gap(16.)
            .children(
                s.preference_sync
                    .error
                    .as_ref()
                    .map(|error| ui::error_callout(error, k).w_full().key("preference-error")),
            )
            .child(content),
        if wide { 24. } else { 16. },
        680.,
    )
    .key(format!("settings-scroll-{selected}"));
    if wide {
        row().w_full().h_full().min_h(0.).child(nav).child(
            col()
                .w(0.)
                .grow(1.)
                .min_h(0.)
                .child(header)
                .child(ui::rule(k))
                .child(body),
        )
    } else {
        col()
            .w_full()
            .h_full()
            .min_h(0.)
            .child(header)
            .child(nav)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Key, KeyEvent, Runtime};

    fn dialog_at(section: SettingsSection) -> Runtime<State> {
        let mut rt = crate::app().headless_runtime(
            (1220., 900.),
            rune::Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.state = State::fixture();
        rt.state.show_settings(section);
        rt.invalidate();
        rt.frame(0.);
        rt
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        let event = KeyEvent {
            key,
            mods: Default::default(),
        };
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.);
    }

    #[test]
    fn escape_clears_shortcut_search_before_closing() {
        let mut rt = dialog_at(SettingsSection::Shortcuts);
        rt.state.shortcut_filter.replace_text("virar");
        rt.update(|_, tx| tx.focus("shortcut-search", true));
        rt.frame(0.);
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.page, crate::Page::Settings);
        assert!(rt.state.shortcut_filter.text.is_empty());
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.page, rt.state.previous_page);
    }
    #[test]
    fn settings_tabs_keep_arrow_navigation_across_resize() {
        let mut rt = dialog_at(SettingsSection::Preferences);
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        let (x, y) = rt.find("settings-tabs/segment1").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        assert_eq!(rt.state.section, SettingsSection::Analysis);
        for size in [(720., 560.), (839., 619.), (840., 620.)] {
            rt.set_viewport(size, 1.);
            rt.invalidate();
            for _ in 0..8 {
                rt.frame(1. / 60.);
            }
        }
        press(&mut rt, Key::Right);
        assert_eq!(rt.state.section, SettingsSection::Shortcuts);
        rt.set_viewport((896., 660.), 1.);
        rt.invalidate();
        for _ in 0..8 {
            rt.frame(1. / 60.);
        }
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.section, SettingsSection::Storage);
    }
}
