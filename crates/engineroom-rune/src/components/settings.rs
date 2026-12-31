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
use rune_kit::{Button, ButtonVariant, ControlSize, Keybind, Kit, SegmentedControl};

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
    let panel = view(s, k, Layout::new([width, height]), &mut popups)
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

fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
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
    let wide = layout.width >= 800.;
    let choose = |s: &mut State, section| {
        s.review.select_open = false;
        s.cancel_clear_history();
        s.show_settings(section);
    };
    let nav = if wide {
        let spots = [
            Spot::Preferences,
            Spot::Analysis,
            Spot::Shortcuts,
            Spot::Data,
            Spot::About,
        ];
        let mut list = col()
            .w(208.)
            .h_full()
            .padding(12.)
            .gap(4.)
            .fill(k.c.bg_base)
            .key("settings-tabs")
            .child(ui::label("EngineRoom", 14., k.c.text_base).px(10.).py(12.));
        for (i, (section, title)) in sections.into_iter().enumerate() {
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
                .on_select(move |s: &mut State, _| choose(s, section))
                .build(k)
                .key(format!("settings-tabs/segment{i}"))
                .on_key(
                    move |s: &mut State, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                        let next = match key.key {
                            rune::Key::Up => (i + sections.len() - 1) % sections.len(),
                            rune::Key::Down => (i + 1) % sections.len(),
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
                );
            list = list.child(icon_motion::feedback(s, item, spots[i]));
        }
        list
    } else {
        let mut kit = ui::segmented_kit(k);
        kit.segments_fit_labels = true;
        let tabs = SegmentedControl::new(&sections.map(|(_, title)| title), Some(selected))
            .label("Seção de configurações")
            .width(Some((layout.width - 32.).min(680.)))
            .on_pick(move |s: &mut State, index, _| choose(s, sections[index].0))
            .build(&kit)
            .key("settings-tabs");
        col().w_full().items_center().py(8.).child(tabs)
    };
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
}
