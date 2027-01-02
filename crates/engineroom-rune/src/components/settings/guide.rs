use super::*;

/// A heading and the shortcuts under it: name, what it does and its keys.
type Shortcut<'a> = (&'a str, &'a str, &'a [&'a str]);
type ShortcutGroup<'a> = (&'a str, &'a [Shortcut<'a>]);

pub(super) fn shortcuts(s: &State, k: &Kit) -> El {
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
    let groups: &[ShortcutGroup] = &[
        (
            "Geral",
            &[
                (
                    "Buscar",
                    "Encontra sessões, revisões do histórico e ações.",
                    search_keys,
                ),
                (
                    "Fechar ou voltar",
                    "Fecha a camada aberta, cancela a ação ou volta uma tela por vez.",
                    &[crate::shortcuts::ESC],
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
            ],
        ),
        (
            "Partida e revisão",
            &[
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
                    "Promover peão",
                    "Escolhe dama, torre, bispo ou cavalo.",
                    &["1–4"],
                ),
                (
                    "Painéis da revisão",
                    "Mostra ou oculta o painel lateral da revisão.",
                    &["Ctrl", "Alt", "B"],
                ),
            ],
        ),
        (
            "Puzzles",
            &[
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
                    "Treino ou próximo puzzle",
                    "Inicia o adaptativo ou avança após a solução.",
                    &["Enter"],
                ),
                (
                    "Dica do puzzle",
                    "Mostra a peça e depois o destino. Conta como erro.",
                    &[crate::shortcuts::HINT],
                ),
                (
                    "Rever puzzle",
                    "Repete os lances com animações ativadas.",
                    &[crate::shortcuts::REPLAY],
                ),
                (
                    "Avanço automático",
                    "Liga ou desliga o avanço ao acertar um puzzle.",
                    &[crate::shortcuts::AUTO],
                ),
            ],
        ),
        (
            "Treino e solução",
            &[
                (
                    "Próximo desafio",
                    "Avança no treino da revisão ou após concluir um puzzle.",
                    &[crate::shortcuts::NEXT],
                ),
                (
                    "Mostrar solução",
                    "Revela a solução no treino da revisão ou em Puzzles. Em Puzzles, conta como erro.",
                    &[crate::shortcuts::SOLUTION],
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
                (
                    "Sair do modo",
                    "Volta à revisão após treino, prévia ou variante. Em puzzles, pausa o treino.",
                    &[crate::shortcuts::ESC],
                ),
            ],
        ),
    ];
    let search = ui::search_field(
        &s.shortcut_filter,
        "Buscar atalho",
        "Buscar por ação ou tecla",
        |s: &mut State| &mut s.shortcut_filter,
        |_| {},
    )
    .build(&ui::field_kit(k))
    .key("shortcut-search");
    let mut query =
        engineroom_backend::text_search::TextSearch::new(&s.shortcut_filter.text.replace('+', " "));
    let mut content = col().w_full().gap(16.).child(search);
    let mut found = false;
    for &(name, rows) in groups {
        let mut matches = rows
            .iter()
            .filter(|&&(title, description, keys)| {
                query.matches(&[name, title, description]) || query.matches(keys)
            })
            .peekable();
        if matches.peek().is_some() {
            found = true;
            let items = matches.map(|&(title, description, keys)| {
                ui::setting(title, description, Keybind::new(keys).build(k), k)
            });
            content = content.child(ui::section(name, ui::setting_list(items, k), k));
        }
    }
    if !found {
        content = content.child(
            ui::label(
                "Nenhum atalho encontrado. Tente outra ação ou tecla.",
                13.,
                k.c.text_muted,
            )
            .wrap()
            .key("shortcut-empty"),
        );
    }
    content
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_search_accepts_key_combinations_and_plain_letters() {
        let mut rt = crate::app().headless_runtime(
            (1100., 800.),
            rune::Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.state = State::fixture();
        rt.state.show_settings(SettingsSection::Shortcuts);
        for query in [
            "shift f10",
            "proximo",
            "solucao",
            "historico",
            "Ctrl+Alt+B",
            "Ctrl Alt B",
        ] {
            rt.state.shortcut_filter.replace_text(query);
            rt.invalidate();
            rt.frame(0.);
            assert!(rt.presented("shortcut-empty").is_none(), "{query}");
        }
    }
}
