//! Local data and application information.
use super::*;
use engineroom_backend::db::stats::StorageStats;
use rune::{Color, TextStyle, el, text};

/// Size of the application mark in the About section.
const MARK: f32 = 40.0;

/// A size as people read it in Portuguese: a decimal comma, and whole bytes.
fn readable_bytes(value: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let size = value as f64;
    let (size, unit) = if size >= GB {
        (size / GB, "GB")
    } else if size >= MB {
        (size / MB, "MB")
    } else if size >= KB {
        (size / KB, "KB")
    } else {
        return format!("{value} B");
    };
    format!("{size:.1} {unit}").replace('.', ",")
}

/// What the file holds beyond the texts counted for the cache and the history:
/// indexes, other tables, and pages a former cleanup left free for reuse.
fn other_bytes(stats: &StorageStats) -> u64 {
    stats
        .db_bytes
        .saturating_sub(stats.cache_bytes.saturating_add(stats.games_bytes))
}

fn note(value: impl Into<String>, k: &Kit) -> El {
    ui::label(value, 12.0, k.c.text_muted).wrap().w_full()
}

pub(super) fn storage(s: &State, k: &Kit) -> El {
    let disabled = s.storage.loading || s.bridge.is_none();
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(ui::section("Uso de espaço", usage(s, disabled, k), k))
        .child(ui::section(
            "Liberar espaço",
            ui::setting(
                "Cache de posições",
                "O Stockfish recalcula as avaliações quando precisar. Suas revisões não mudam.",
                ui::action(
                    "clear-cache",
                    Button::new("Limpar cache")
                        .control_size(ControlSize::Large)
                        .disabled(disabled),
                    k,
                )
                .on_press(|s: &mut State| s.clear_storage(false)),
                k,
            ),
            k,
        ))
        .child(ui::section(
            "Apagar dados",
            history_removal(s, disabled, k),
            k,
        ))
        // Results come last, so nothing above moves under the pointer.
        .children(
            s.storage
                .error
                .as_ref()
                .map(|error| ui::error_callout(error, k).w_full().key("storage-error")),
        )
        .children(s.storage.message.as_ref().map(|message| {
            ui::success_callout(message, k)
                .w_full()
                .key("storage-message")
        }))
}

fn usage(s: &State, disabled: bool, k: &Kit) -> El {
    let (total, caption) = match (&s.storage.stats, s.storage.loading) {
        (Some(stats), loading) => (
            readable_bytes(stats.db_bytes),
            if loading {
                "Atualizando…"
            } else {
                "em uso neste computador"
            },
        ),
        (None, true) => ("—".into(), "Calculando o espaço usado…"),
        (None, false) => ("—".into(), "Tamanho dos dados locais indisponível"),
    };
    let mut content = col().w_full().gap(14.0).child(
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(
                col()
                    .key("storage-database")
                    .role("status")
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(ui::heading(&total, k))
                    .child(note(caption, k)),
            )
            .child(
                ui::action(
                    "refresh-storage",
                    Button::new("Atualizar")
                        .control_size(ControlSize::Large)
                        .disabled(disabled),
                    k,
                )
                .on_press(|s: &mut State| s.refresh_storage()),
            ),
    );
    if let Some(stats) = &s.storage.stats {
        let parts = [
            (
                "storage-history",
                "Histórico de revisões",
                stats.games_bytes,
                k.c.bg_accent,
            ),
            (
                "storage-cache",
                "Cache de posições",
                stats.cache_bytes,
                k.c.icon_faint,
            ),
            (
                "storage-other",
                "Outros dados e espaço reutilizável",
                other_bytes(stats),
                k.c.layer_04,
            ),
        ];
        content = content
            .child(composition(&parts.map(|(_, _, bytes, color)| (bytes, color)), k))
            .child(
                col()
                    .w_full()
                    .gap(8.0)
                    .children(parts.map(|(key, title, bytes, color)| {
                        row()
                            .key(key)
                            .w_full()
                            .gap(8.0)
                            .center_y()
                            .child(el().size(8.0, 8.0).radius(4.0).fill(color).a11y_hidden())
                            .child(
                                ui::label(title, 13.0, k.c.text_base)
                                    .wrap()
                                    .grow(1.0)
                                    .min_w(0.0),
                            )
                            .child(ui::mono(readable_bytes(bytes), 12.0, k.c.text_muted))
                    })),
            )
            .child(note(
                "O arquivo não diminui após uma limpeza: o espaço liberado é reutilizado pelo EngineRoom.",
                k,
            ));
    }
    content
}

/// How the file divides, as one bar. The list under it says the same in words.
fn composition(parts: &[(u64, Color)], k: &Kit) -> El {
    let total = parts.iter().map(|(bytes, _)| *bytes as f64).sum::<f64>();
    row()
        .w_full()
        .h(8.0)
        .gap(2.0)
        .radius(ui::RADIUS_DETAIL)
        .clip_rounded(ui::RADIUS_DETAIL)
        .fill(if total > 0.0 {
            Color::TRANSPARENT
        } else {
            k.c.layer_02
        })
        .a11y_hidden()
        .children(
            parts
                .iter()
                .filter(|(bytes, _)| *bytes > 0)
                .map(|(bytes, color)| {
                    // A small part stays visible instead of rounding to nothing.
                    el().h_full()
                        .w(0.0)
                        .min_w(3.0)
                        .grow((*bytes as f64 / total * 100.0) as f32)
                        .fill(*color)
                }),
        )
}

/// The one loss nothing can bring back: asked for here, confirmed right below.
fn history_removal(s: &State, disabled: bool, k: &Kit) -> El {
    let confirming = s.storage.confirm_clear_history;
    let request = ui::action(
        "clear-history",
        Button::new("Apagar histórico…")
            .icon(&super::super::icons::TRASH)
            .control_size(ControlSize::Large)
            .expanded(confirming)
            .disabled(disabled),
        k,
    )
    .on_press(|s: &mut State, tx: &mut rune::Tx| {
        if s.storage.confirm_clear_history {
            s.cancel_clear_history();
        } else {
            s.request_clear_history();
            // The question opens under the fold of a small window.
            tx.scroll_into_view("clear-history-question");
        }
    });
    let content = col().w_full().child(ui::setting(
        "Histórico de revisões",
        "Remove todas as partidas salvas e suas análises.",
        request,
        k,
    ));
    if !confirming {
        return content;
    }
    let size = s
        .storage
        .stats
        .as_ref()
        .map(|stats| format!(" ({})", readable_bytes(stats.games_bytes)))
        .unwrap_or_default();
    let question = "Apagar todo o histórico de revisões?";
    content.child(ui::disclosed(
        col()
            .key("clear-history-question")
            .role("group")
            .label(question)
            .focus_return("clear-history")
            .w_full()
            .pt(14.0)
            .gap(12.0)
            .child(ui::rule(k))
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(question)
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base)
                            .wrap()
                            .w_full(),
                    )
                    .child(note(
                        format!("As partidas salvas e suas análises{size} serão removidas deste computador. O cache de posições é mantido. Esta ação não pode ser desfeita."),
                        k,
                    )),
            )
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        ui::action("cancel-clear-history", ui::escape_button("Cancelar")
                            .control_size(ControlSize::Large)
                            .disabled(disabled), k)
                            .on_press(|s: &mut State| s.cancel_clear_history()),
                    )
                    .child(
                        ui::action("confirm-clear-history", Button::new("Apagar histórico")
                            .icon(&super::super::icons::TRASH)
                            .variant(ButtonVariant::Danger)
                            .control_size(ControlSize::Large)
                            .disabled(disabled), k)
                            .on_press(|s: &mut State| s.clear_storage(true)),
                    ),
            ),
    ))
}

/// The application mark, decoded once from the embedded drawing.
fn mark() -> &'static rune::Image {
    static IMAGE: std::sync::OnceLock<rune::Image> = std::sync::OnceLock::new();
    let image = IMAGE.get_or_init(|| {
        rune::ImageCache::new(std::sync::Arc::new(|| {})).svg(
            include_bytes!("../../../../../docs/brand/engineroom-icon.svg").as_slice(),
            MARK,
            3.0,
        )
    });
    image.wait().expect("embedded EngineRoom mark must decode");
    image
}

pub(super) fn about(s: &State, k: &Kit) -> El {
    let identity = row()
        .w_full()
        .gap(14.0)
        .center_y()
        .child(
            el().size(MARK, MARK)
                .pixels_fit(mark().pixels(), rune::SurfaceFit::Fit)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("EngineRoom")
                        .font(TextStyle::new(16.0, 600.0).lh(22.0))
                        .color(k.c.text_base),
                )
                .child(
                    ui::label(
                        concat!("Versão ", env!("CARGO_PKG_VERSION")),
                        13.0,
                        k.c.text_muted,
                    )
                    .key("about-version"),
                ),
        );
    let information = col()
        .w_full()
        .gap(14.0)
        .child(identity)
        .child(
            ui::label(
                "Revise partidas de xadrez localmente com Stockfish.",
                13.0,
                k.c.text_base,
            )
            .wrap()
            .w_full(),
        )
        .child(ui::rule(k))
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(8.0)
                .child(ui::label("Licença", 13.0, k.c.text_muted).grow(1.0))
                .child(ui::label("GPL-3.0 ou posterior", 13.0, k.c.text_base)),
        );
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(ui::section("Aplicativo", information, k))
        .child(update_section(s, k))
}

/// Key, label, weight and effect of the one button an update state offers.
type UpdateAction = (&'static str, &'static str, ButtonVariant, fn(&mut State));

/// What the update section says and offers in one state of the updater.
struct UpdateView {
    title: String,
    detail: &'static str,
    action: Option<UpdateAction>,
}

fn update_view(status: &crate::updater::Status) -> UpdateView {
    use crate::updater::Status;
    let view = |title: String, detail, action| UpdateView {
        title,
        detail,
        action,
    };
    let check: fn(&mut State) = |s| s.updater.check();
    match status {
        Status::Idle => view(
            "Verifique se há uma nova versão".into(),
            "Nada é baixado sem a sua confirmação.",
            Some((
                "update-check",
                "Verificar agora",
                ButtonVariant::Neutral,
                check,
            )),
        ),
        Status::Current => view(
            "Você está em dia".into(),
            "Esta é a versão mais recente.",
            Some((
                "update-check",
                "Verificar agora",
                ButtonVariant::Neutral,
                check,
            )),
        ),
        Status::Unsupported => view(
            "Atualizações fora do aplicativo".into(),
            "Atualize pelo instalador da sua distribuição.",
            None,
        ),
        Status::Checking => view(
            "Verificando atualizações…".into(),
            "Você pode continuar usando o EngineRoom.",
            None,
        ),
        Status::Available(package) => view(
            format!("Versão {} disponível", package.version),
            "Você escolhe quando instalar depois do download.",
            Some(("update-download", "Baixar", ButtonVariant::Submit, |s| {
                s.updater.download();
            })),
        ),
        Status::Downloading(package, _) => view(
            format!("Baixando versão {}", package.version),
            "Você pode continuar usando o EngineRoom.",
            Some(("update-cancel", "Cancelar", ButtonVariant::Neutral, |s| {
                s.updater.cancel();
            })),
        ),
        Status::Ready(package, _) => view(
            format!("Versão {} pronta para instalar", package.version),
            "O EngineRoom será fechado e aberto novamente.",
            Some((
                "update-install",
                "Instalar e reiniciar",
                ButtonVariant::Submit,
                |s| {
                    s.flush_workspace();
                    s.updater.install();
                },
            )),
        ),
        Status::Installing => view(
            "Preparando instalação…".into(),
            "O EngineRoom será reiniciado em seguida.",
            None,
        ),
        Status::Error => view(
            "Não foi possível concluir a atualização".into(),
            "Confira a conexão com a internet e tente novamente.",
            Some((
                "update-retry",
                "Tentar novamente",
                ButtonVariant::Neutral,
                check,
            )),
        ),
    }
}

fn update_section(s: &State, k: &Kit) -> El {
    use crate::updater::Status;
    let status = &s.updater.status;
    let view = update_view(status);
    let working = matches!(
        status,
        Status::Checking | Status::Downloading(..) | Status::Installing
    );
    let title = if working {
        ui::analysis_label(&view.title, k.ty.ui_medium, s, k)
    } else {
        text(view.title)
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap()
            .w_full()
    };
    let mut summary = row()
        .w_full()
        .flex_wrap()
        .gap(12.0)
        .center_y()
        .min_h(40.0)
        .child(
            col()
                .key("update-status")
                .role(if matches!(status, Status::Error) {
                    "alert"
                } else {
                    "status"
                })
                .grow(1.0)
                .min_w(200.0)
                .gap(4.0)
                .child(title)
                .child(note(view.detail, k)),
        );
    if let Some((key, label, variant, press)) = view.action {
        summary = summary.child(
            ui::action(
                key,
                Button::new(label)
                    .variant(variant)
                    .control_size(ControlSize::Large),
                k,
            )
            .on_press(press),
        );
    }
    let mut content = col().w_full().gap(12.0).child(summary);
    if let Status::Downloading(_, percent) = status {
        // Outside the live status: a screen reader is not told every percent.
        content = content.child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    rune_kit::Progress::new(Some(f32::from(*percent) / 100.0))
                        .build(k)
                        .label("Download da atualização")
                        .key("update-progress")
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    row()
                        .w(36.0)
                        .justify_end()
                        .child(ui::mono(format!("{percent}%"), 12.0, k.c.text_muted))
                        .a11y_hidden(),
                ),
        );
    }
    ui::section("Atualizações", content, k).key("settings-updates")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app, state::Page};
    use rune::{Env, Runtime};

    fn shown(size: (f32, f32), section: SettingsSection, edit: fn(&mut State)) -> Runtime<State> {
        let mut rt = app().headless_runtime(
            size,
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        rt.state.page = Page::Settings;
        rt.state.section = section;
        edit(&mut rt.state);
        rt.invalidate();
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    const SIZES: [(f32, f32); 3] = [(1440.0, 1080.0), (900.0, 700.0), (720.0, 560.0)];

    fn stats(cache_bytes: u64, games_bytes: u64, db_bytes: u64) -> StorageStats {
        StorageStats {
            cache_bytes,
            games_bytes,
            db_bytes,
        }
    }

    #[test]
    fn sizes_read_in_portuguese() {
        for (bytes, expected) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1536, "1,5 KB"),
            (12 * 1024 * 1024, "12,0 MB"),
            (3 * 1024 * 1024 * 1024, "3,0 GB"),
        ] {
            assert_eq!(readable_bytes(bytes), expected);
        }
    }

    #[test]
    fn what_the_parts_do_not_cover_is_never_negative() {
        assert_eq!(other_bytes(&stats(10, 20, 100)), 70);
        assert_eq!(other_bytes(&stats(80, 80, 100)), 0);
    }

    #[test]
    fn storage_keeps_its_parts_and_actions_at_every_size() {
        for size in SIZES {
            let rt = shown(size, SettingsSection::Storage, |s| {
                s.storage.stats = Some(stats(4096, 9000, 65536));
                s.storage.confirm_clear_history = true;
            });
            for key in [
                "storage-database",
                "storage-cache",
                "storage-history",
                "refresh-storage",
                "clear-cache",
                "clear-history",
                "cancel-clear-history",
                "confirm-clear-history",
            ] {
                let [x, _, w, _] = rt.presented(key).unwrap_or_else(|| panic!("{key}")).0;
                assert!(w > 0.0 && x >= 0.0 && x + w <= size.0, "{key} at {size:?}");
            }
        }
    }

    #[test]
    fn history_is_only_offered_for_removal_after_the_question() {
        let rt = shown(SIZES[0], SettingsSection::Storage, |s| {
            s.storage.stats = Some(stats(0, 0, 0));
        });
        assert!(rt.presented("clear-history").is_some());
        assert!(rt.presented("confirm-clear-history").is_none());
    }

    #[test]
    fn every_update_state_offers_its_own_action() {
        use crate::updater::Status;
        for (status, key) in [
            (Status::Idle, Some("update-check")),
            (Status::Current, Some("update-check")),
            (Status::Error, Some("update-retry")),
            (Status::Unsupported, None),
            (Status::Checking, None),
            (Status::Installing, None),
        ] {
            assert_eq!(update_view(&status).action.map(|action| action.0), key);
        }
        for size in SIZES {
            let rt = shown(size, SettingsSection::About, |s| s.updater.show_demo(true));
            assert!(rt.presented("update-cancel").is_some());
            assert!(rt.presented("update-progress").is_some());
            let rt = shown(size, SettingsSection::About, |s| s.updater.show_demo(false));
            assert!(rt.presented("update-download").is_some());
            assert!(rt.presented("update-progress").is_none());
        }
    }

    fn settle(rt: &mut Runtime<State>) {
        rt.invalidate();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} must exist"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn wait_for_storage(rt: &mut Runtime<State>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rt.state.storage.loading {
            assert!(
                std::time::Instant::now() < deadline,
                "storage never answered"
            );
            rt.state.poll_bridge();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        settle(rt);
    }

    #[test]
    fn clearing_the_history_asks_in_view_and_reports_the_result() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = shown((720.0, 560.0), SettingsSection::Storage, |_| {});
        rt.state.bridge = Some(crate::bridge::Bridge::with_data_dir(
            dir.path().to_path_buf(),
        ));
        rt.state.refresh_storage();
        wait_for_storage(&mut rt);
        assert!(rt.state.storage.stats.is_some());

        rt.wheel(400.0, 400.0, -2000.0);
        settle(&mut rt);
        tap(&mut rt, "clear-history");
        assert!(rt.state.storage.confirm_clear_history);
        let [_, y, _, h] = rt.presented("confirm-clear-history").unwrap().0;
        assert!(y >= 0.0 && y + h <= 560.0, "the question opens in view");

        tap(&mut rt, "cancel-clear-history");
        assert!(!rt.state.storage.confirm_clear_history);
        assert!(rt.state.storage.message.is_none());

        tap(&mut rt, "clear-history");
        tap(&mut rt, "confirm-clear-history");
        wait_for_storage(&mut rt);
        assert_eq!(
            rt.state.storage.message.as_deref(),
            Some("Histórico apagado.")
        );
        assert!(rt.presented("storage-message").is_some());
        assert!(rt.presented("clear-history-question").is_none());

        tap(&mut rt, "clear-cache");
        wait_for_storage(&mut rt);
        assert_eq!(rt.state.storage.message.as_deref(), Some("Cache limpo."));
    }
}
