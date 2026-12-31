//! Desktop settings and application information.
use super::ui;
use crate::{
    layout::Layout,
    state::{SettingsSection, State},
};
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Keybind, Kit, SegmentedControl};

mod controls;
mod data;
mod guide;
use guide::shortcuts;
use data::{about, storage};
use controls::{analysis, preferences};

pub fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let selected = match s.section {
        SettingsSection::Preferences => 0,
        SettingsSection::Analysis => 1,
        SettingsSection::Shortcuts => 2,
        SettingsSection::Storage => 3,
        SettingsSection::About => 4,
    };
    // In a small window a tab takes the room its name needs, not an equal share.
    let mut tabs_kit = ui::segmented_kit(k);
    tabs_kit.segments_fit_labels = true;
    let tabs = SegmentedControl::new(
        &["Preferências", "Análise", "Atalhos", "Dados", "Sobre"],
        Some(selected),
    )
    .label("Seção de configurações")
    .width(Some(
        (layout.width - 2.0 * layout.padding()).min(ui::COLUMN),
    ))
    .on_pick(|s: &mut State, index, _| {
        s.review.select_open = false;
        s.show_settings(match index {
            0 => SettingsSection::Preferences,
            1 => SettingsSection::Analysis,
            2 => SettingsSection::Shortcuts,
            3 => SettingsSection::Storage,
            _ => SettingsSection::About,
        });
    })
    .build(&tabs_kit)
    .key("settings-tabs");
    let content = match s.section {
        SettingsSection::Preferences => preferences(s, k).key("settings-preferences"),
        SettingsSection::Analysis => analysis(s, k, layers).key("settings-analysis"),
        SettingsSection::Shortcuts => shortcuts(s, k).key("settings-shortcuts"),
        SettingsSection::Storage => storage(s, k).key("settings-storage"),
        SettingsSection::About => about(s, k).key("settings-about"),
    };
    ui::screen(
        ui::bar("Configurações", None, k),
        ui::page(
            "settings-page",
            col()
                .gap(ui::PAGE_GAP)
                .child(tabs)
                .children(
                    s.preference_sync
                        .error
                        .as_ref()
                        .map(|error| ui::error_callout(error, k).w_full().key("preference-error")),
                )
                .child(content),
            layout.padding(),
            ui::COLUMN,
        ),
    )
}
