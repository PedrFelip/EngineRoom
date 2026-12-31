//! Desktop settings and application information.
use super::ui;
use crate::{
    layout::Layout,
    state::{Appearance, SettingsSection, State},
};
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Keybind, Kit, SegmentedControl, Select};

fn toggle(key: &str, title: &str, value: bool, change: fn(&mut State), k: &Kit) -> El {
    ui::switch::<State>(key, title, value, change, k)
}
fn preferences(s: &State, k: &Kit) -> El {
    let theme = SegmentedControl::new(
        &["Escuro", "Claro"],
        Some(usize::from(s.preferences.appearance == Appearance::Light)),
    )
    .label("Tema da interface")
    .width(Some(220.0))
    .on_pick(|s: &mut State, index, _| {
        s.set_appearance(if index == 0 {
            Appearance::Dark
        } else {
            Appearance::Light
        });
    })
    .build(&ui::segmented_kit(k))
    .key("appearance");
    let sound = toggle(
        "sound",
        "Som ao avançar lance",
        s.preferences.sound,
        |s| s.preferences.sound = !s.preferences.sound,
        k,
    );
    let volume = ui::slider::<State>(
        "volume",
        "Volume do som",
        s.preferences.volume,
        |s| s.preferences.volume,
        |s, v| {
            if s.preferences.sound {
                s.preferences.volume = v;
            }
        },
        k,
    );
    let volume = if s.preferences.sound {
        volume
    } else {
        volume.disabled(true).opacity(0.4)
    };
    let volume = row().gap(14.0).center_y().child(volume).child(
        ui::label(
            format!("{:.0}%", s.preferences.volume * 100.0),
            12.0,
            k.c.text_muted,
        )
        .w(34.0),
    );
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(ui::section(
            "Aparência",
            col().child(ui::setting(
                "Tema",
                "Escolha a aparência clara ou escura.",
                theme,
                k,
            )),
            k,
        ))
        .child(ui::section(
            "Som",
            col()
                .gap(8.0)
                .child(ui::setting(
                    "Som ao avançar lance",
                    "Toca um som ao avançar pela partida.",
                    sound,
                    k,
                ))
                .child(ui::rule(k))
                .child(ui::setting(
                    "Volume",
                    "Intensidade dos sons de movimentação.",
                    volume,
                    k,
                )),
            k,
        ))
        .child(ui::section(
            "Movimento",
            col().child(ui::setting(
                "Reduzir animações",
                "Mantém as transições discretas ao navegar.",
                toggle(
                    "reduce-motion",
                    "Reduzir animações",
                    s.preferences.reduced_motion,
                    |s| {
                        s.preferences.reduced_motion = !s.preferences.reduced_motion;
                        s.icon_hover.clear();
                    },
                    k,
                ),
                k,
            )),
            k,
        ))
}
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
fn analysis(s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let line = s.preferences.lines.to_string();
    let lines = Select::new("lines", &["1", "2", "3", "4", "5"])
        .label("Linhas candidatas")
        .width(140.0)
        .current(Some(&line))
        .open(s.review.select_open)
        .on_toggle(|s: &mut State| s.review.select_open = !s.review.select_open)
        .on_close(|s: &mut State| s.review.select_open = false)
        .on_choose(|s: &mut State, v, _| {
            s.preferences.lines = v.parse().unwrap_or(1);
            s.review.select_open = false;
        })
        .build(k, layers);
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(ui::section(
            "Durante a revisão",
            col()
                .gap(8.0)
                .child(ui::setting(
                    "Motor ao vivo",
                    "Analisar a posição selecionada durante a navegação.",
                    toggle(
                        "live-engine",
                        "Motor ao vivo",
                        s.preferences.live_engine,
                        State::toggle_live_engine,
                        k,
                    ),
                    k,
                ))
                .child(ui::rule(k))
                .child(ui::setting(
                    "Feedback dos lances",
                    "Mostrar a classificação ao avançar pela partida.",
                    toggle(
                        "feedback",
                        "Feedback dos lances",
                        s.preferences.feedback,
                        |s| s.preferences.feedback = !s.preferences.feedback,
                        k,
                    ),
                    k,
                ))
                .child(ui::rule(k))
                .child(ui::setting(
                    "Linhas candidatas",
                    "Número de alternativas exibidas pelo motor.",
                    lines,
                    k,
                )),
            k,
        ))
        .child(ui::section(
            "Recursos do Stockfish",
            col()
                .gap(8.0)
                .child(ui::setting(
                    "Threads",
                    &format!("{} threads selecionadas", s.preferences.threads),
                    ui::slider::<State>(
                        "threads",
                        "Threads do motor",
                        (s.preferences.threads as f32 - 1.0) / 7.0,
                        |s| (s.preferences.threads as f32 - 1.0) / 7.0,
                        |s, v| s.preferences.threads = (1.0 + v * 7.0).round() as usize,
                        k,
                    ),
                    k,
                ))
                .child(ui::rule(k))
                .child(ui::setting(
                    "Memória Hash",
                    &format!("{} MB selecionados", s.preferences.hash_mb),
                    ui::slider::<State>(
                        "hash",
                        "Memória Hash",
                        (s.preferences.hash_mb as f32 - 64.0) / 960.0,
                        |s| (s.preferences.hash_mb as f32 - 64.0) / 960.0,
                        |s, v| s.preferences.hash_mb = 64 + (v * 15.0).round() as usize * 64,
                        k,
                    ),
                    k,
                )),
            k,
        ))
        .child(ui::section("Verificar Stockfish", probe(s, k), k))
        .child(
            ui::label(
                "As preferências são salvas neste computador.",
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full(),
        )
}
fn probe(s: &State, k: &Kit) -> El {
    let running = matches!(s.engine_probe, crate::engine_probe::Status::Running);
    let mut content = col()
        .gap(10.0)
        .child(
            ui::label(
                "Verifique se o Stockfish está disponível para analisar partidas.",
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full(),
        )
        .child(
            Button::new(if running {
                "Testando…"
            } else {
                "Testar Stockfish"
            })
            .control_size(ControlSize::ExtraLarge)
            .disabled(running || s.bridge.is_none())
            .build(k)
            .key("test-engine")
            .on_press(|s: &mut State| s.start_engine_probe()),
        );
    match &s.engine_probe {
        crate::engine_probe::Status::Success(name) => {
            content = content.child(
                ui::success_callout(name.as_deref().unwrap_or("Stockfish respondeu"), k).w_full(),
            );
        }
        crate::engine_probe::Status::Error(error) => {
            content = content.child(ui::error_callout(error, k).w_full());
        }
        crate::engine_probe::Status::Idle | crate::engine_probe::Status::Running => {}
    }
    content
}
fn readable_bytes(value: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let value = value as f64;
    if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{value:.1} B")
    }
}
fn storage_action(key: &str, title: &str, disabled: bool, k: &Kit) -> El {
    Button::new(title)
        .control_size(ControlSize::ExtraLarge)
        .disabled(disabled)
        .build(k)
        .key(key)
}
fn storage_destructive(key: &str, title: &str, disabled: bool, k: &Kit) -> El {
    Button::new(title)
        .icon(&super::icons::TRASH)
        .control_size(ControlSize::ExtraLarge)
        .disabled(disabled)
        .build(k)
        .key(key)
}
fn storage(s: &State, k: &Kit) -> El {
    let disabled = s.storage.loading || s.bridge.is_none();
    let mut details = col().w_full().gap(8.0);
    if s.storage.loading {
        details = details.child(ui::label("Carregando dados locais…", 12.0, k.c.text_muted));
    }
    if let Some(error) = &s.storage.error {
        details = details.child(ui::error_callout(error, k).w_full());
    }
    if let Some(message) = &s.storage.message {
        details = details.child(ui::success_callout(message, k).w_full());
    }
    if let Some(stats) = &s.storage.stats {
        details = details
            .child(
                ui::setting(
                    "Cache de posições",
                    "Avaliações do Stockfish reutilizadas entre revisões.",
                    ui::label(readable_bytes(stats.cache_bytes), 13.0, k.c.text_base),
                    k,
                )
                .key("storage-cache"),
            )
            .child(ui::rule(k))
            .child(
                ui::setting(
                    "Histórico de revisões",
                    "Partidas revisadas guardadas no banco local.",
                    ui::label(readable_bytes(stats.games_bytes), 13.0, k.c.text_base),
                    k,
                )
                .key("storage-history"),
            )
            .child(ui::rule(k))
            .child(
                ui::setting(
                    "Arquivo de dados",
                    "Tamanho total dos dados locais no disco.",
                    ui::label(readable_bytes(stats.db_bytes), 13.0, k.c.text_base),
                    k,
                )
                .key("storage-database"),
            );
    } else if !s.storage.loading && s.storage.error.is_none() {
        details = details.child(
            ui::label("Nenhum dado local encontrado.", 13.0, k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    let actions = row()
        .flex_wrap()
        .gap(8.0)
        .child(
            storage_action("refresh-storage", "Atualizar", disabled, k)
                .on_press(|s: &mut State| s.refresh_storage()),
        )
        .child(
            storage_destructive("clear-cache", "Limpar cache", disabled, k)
                .on_press(|s: &mut State| s.clear_storage(false)),
        )
        .child(
            storage_destructive("clear-history", "Limpar histórico", disabled, k)
                .on_press(|s: &mut State| s.request_clear_history()),
        );
    let mut maintenance = col().w_full().gap(8.0)
        .child(ui::label("Limpar o cache remove avaliações reutilizáveis. Limpar o histórico remove as revisões salvas.", 12.0, k.c.text_muted).wrap().w_full())
        .child(actions);
    if s.storage.confirm_clear_history {
        maintenance = maintenance.child(ui::rule(k)).child(
            col()
                .gap(10.0)
                .child(ui::label(
                    "Apagar todo o histórico de revisões?",
                    14.0,
                    k.c.text_base,
                ))
                .child(
                    ui::label(
                        "As partidas salvas e suas análises serão removidas deste computador. O cache de posições é mantido. Esta ação não pode ser desfeita.",
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap(8.0)
                        .child(
                            ui::escape_button("Cancelar")
                                .control_size(ControlSize::ExtraLarge)
                                .disabled(disabled)
                                .build(k)
                                .key("cancel-clear-history")
                                .on_press(|s: &mut State| s.cancel_clear_history()),
                        )
                        .child(
                            Button::new("Apagar histórico")
                                .icon(&super::icons::TRASH)
                                .variant(ButtonVariant::Danger)
                                .control_size(ControlSize::ExtraLarge)
                                .disabled(disabled)
                                .build(k)
                                .key("confirm-clear-history")
                                .on_press(|s: &mut State| s.clear_storage(true)),
                        ),
                ),
        );
    }
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(ui::section("Dados locais", details, k))
        .child(ui::section("Manutenção", maintenance, k))
}
fn about(s: &State, k: &Kit) -> El {
    let information = ui::section(
        "EngineRoom",
        col()
            .gap(8.0)
            .child(
                ui::label(
                    "Revise partidas de xadrez localmente com Stockfish.",
                    14.0,
                    k.c.text_base,
                )
                .wrap(),
            )
            .child(ui::label(
                concat!("Versão ", env!("CARGO_PKG_VERSION")),
                13.0,
                k.c.text_muted,
            ))
            .child(ui::label(
                "Licença GPL-3.0 ou posterior",
                13.0,
                k.c.text_muted,
            )),
        k,
    );
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(information)
        .child(update_section(s, k))
}

fn update_section(s: &State, k: &Kit) -> El {
    use crate::updater::Status;
    type UpdateAction = (&'static str, &'static str, fn(&mut State));
    let (status, action, progress): (String, Option<UpdateAction>, Option<u8>) =
        match &s.updater.status {
            Status::Idle | Status::Current => (
                if matches!(s.updater.status, Status::Current) {
                    "Você está em dia"
                } else {
                    "Verifique se há uma nova versão"
                }
                .into(),
                Some(("update-check", "Verificar agora", |s| s.updater.check())),
                None,
            ),
            Status::Unsupported => (
                "Atualize pelo instalador da sua distribuição".into(),
                None,
                None,
            ),
            Status::Checking => ("Verificando atualizações…".into(), None, None),
            Status::Available(package) => (
                format!("Versão {} disponível", package.version),
                Some(("update-download", "Baixar", |s| s.updater.download())),
                None,
            ),
            Status::Downloading(package, percent) => (
                format!("Baixando versão {} · {percent}%", package.version),
                Some(("update-cancel", "Cancelar", |s| s.updater.cancel())),
                Some(*percent),
            ),
            Status::Ready(package, _) => (
                format!("Versão {} pronta para instalar", package.version),
                Some(("update-install", "Instalar e reiniciar", |s| {
                    s.flush_workspace();
                    s.updater.install();
                })),
                None,
            ),
            Status::Installing => ("Preparando instalação…".into(), None, None),
            Status::Error => (
                "Não foi possível concluir a atualização".into(),
                Some(("update-retry", "Tentar novamente", |s| s.updater.check())),
                None,
            ),
        };
    let title = if progress.is_some() {
        ui::analysis_label(&status, rune::TextStyle::new(14.0, 500.0), s, k)
    } else {
        ui::label(status, 14.0, k.c.text_base).wrap()
    };
    let mut summary = row()
        .w_full()
        .flex_wrap()
        .gap(12.0)
        .center_y()
        .child(col().grow(1.0).child(title));
    if let Some((key, label, press)) = action {
        let variant = match &s.updater.status {
            Status::Available(_) | Status::Ready(..) => ButtonVariant::Submit,
            Status::Downloading(..) => ButtonVariant::Ghost,
            _ => ButtonVariant::Neutral,
        };
        summary = summary.child(
            Button::new(label)
                .variant(variant)
                .control_size(ControlSize::ExtraLarge)
                .build(k)
                .key(key)
                .on_press(press),
        );
    }
    let mut content = col().gap(10.0).child(summary);
    if let Some(percent) = progress {
        content = content.child(
            rune_kit::Progress::new(Some(f32::from(percent) / 100.0))
                .build(k)
                .key("update-progress"),
        );
    }
    ui::section("Atualizações", content, k).key("settings-updates")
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
