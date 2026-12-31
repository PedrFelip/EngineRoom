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
use data::{about, storage};
use controls::{analysis, preferences};

fn shortcuts(k: &Kit) -> El {
    let sidebar_keys: &[&str] = if cfg!(target_os = "macos") {
        &["⌘", "B"]
    } else {
        &["Ctrl", "B"]
    };
    let search_keys: &[&str] = if cfg!(target_os = "macos") {
        &["⌘", "K"]
    } else {
        &["Ctrl", "K"]
    };
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "Buscar",
            "Encontra sessões, revisões salvas e ações.",
            search_keys,
        ),
        (
            "Fechar ou voltar",
            "Fecha a camada aberta, cancela a ação ou volta uma tela por vez.",
            &[crate::shortcuts::ESC],
        ),
        (
            "Lance anterior",
            "Volta um lance na revisão ou na partida.",
            &["←"],
        ),
        (
            "Próximo lance",
            "Avança um lance na revisão ou na partida.",
            &["→"],
        ),
        (
            "Primeiro lance",
            "Volta para o início da partida.",
            &["Home"],
        ),
        ("Último lance", "Avança para o fim da partida.", &["End"]),
        (
            "Momento crítico anterior",
            "Pula para o momento crítico anterior na revisão.",
            &["Shift", "←"],
        ),
        (
            "Momento crítico próximo",
            "Pula para o momento crítico próximo na revisão.",
            &["Shift", "→"],
        ),
        (
            "Virar tabuleiro",
            "Inverte a orientação das cores.",
            &[crate::shortcuts::FLIP],
        ),
        (
            "Painéis da revisão",
            "Mostra ou oculta o painel lateral da revisão.",
            &["Ctrl", "Alt", "B"],
        ),
        (
            "Barra lateral",
            "Mostra ou oculta a barra lateral de sessões.",
            sidebar_keys,
        ),
        (
            "Opções da sessão",
            "Abre o menu da sessão ou pasta focada.",
            &["Shift", "F10"],
        ),
        (
            "Treino adaptativo",
            "Começa ou continua o treino na tela de puzzles.",
            &["1"],
        ),
        (
            "Puzzle diário",
            "Abre o puzzle do dia na tela de puzzles.",
            &["2"],
        ),
        (
            "Dica do puzzle",
            "Mostra a peça e depois o destino. Conta como erro.",
            &[crate::shortcuts::HINT],
        ),
        (
            "Mostrar solução",
            "Revela a solução no treino da revisão ou em Puzzles. Em Puzzles, conta como erro.",
            &[crate::shortcuts::SOLUTION],
        ),
        (
            "Próximo desafio",
            "Avança no treino da revisão ou após concluir um puzzle.",
            &[crate::shortcuts::NEXT],
        ),
        (
            "Avanço automático",
            "Liga ou desliga o avanço ao acertar um puzzle.",
            &[crate::shortcuts::AUTO],
        ),
        (
            "Sair do modo",
            "Volta à revisão após treino, prévia ou variante. Em puzzles, pausa o treino.",
            &[crate::shortcuts::ESC],
        ),
        (
            "Rever puzzle",
            "Repete os lances com animações ativadas.",
            &[crate::shortcuts::REPLAY],
        ),
        (
            "Treino ou próximo puzzle",
            "Inicia o adaptativo ou avança após a solução.",
            &["Enter"],
        ),
        (
            "Promover peão",
            "Escolhe dama, torre, bispo ou cavalo.",
            &["1–4"],
        ),
        (
            "Pular no treino",
            "Pula o desafio da revisão.",
            &[crate::shortcuts::SKIP],
        ),
        (
            "Navegar na prévia ou solução",
            "Percorre anotações ou a linha revelada no treino.",
            &["← / →"],
        ),
        (
            "Reiniciar linha",
            "Volta ao início da solução revelada no treino.",
            &["Home"],
        ),
    ];
    let mut content = col().w_full();
    for &(title, description, keys) in rows {
        content = content.child(ui::setting(
            title,
            description,
            Keybind::new(keys).build(k),
            k,
        ));
    }
    ui::section("Atalhos de teclado", content, k)
}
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
        SettingsSection::Shortcuts => shortcuts(k).key("settings-shortcuts"),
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
