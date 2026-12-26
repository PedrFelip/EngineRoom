//! Ordered shutdown of the [`Backend`].
//!
//! Dropping the backend coordinates three deadlines over the same
//! runtime: tracked engine jobs (play/probe) and the session actor's
//! teardown are awaited up to [`ENGINE_SHUTDOWN_GRACE`], so the engine
//! lease is only released after its processes stopped; exports and the
//! remaining actors share [`SHUTDOWN_GRACE`]; a cancelled puzzle library
//! update gets [`PUZZLE_UPDATE_GRACE`]; and the runtime itself is
//! shut down with the time left, so a stuck blocking task cannot hang the
//! drop.
use super::{Backend, ENGINE_SHUTDOWN_GRACE, PUZZLE_UPDATE_GRACE, SHUTDOWN_GRACE};
use std::time::Instant;

impl Drop for Backend {
    fn drop(&mut self) {
        let inner = &self.handle.inner;
        let started = Instant::now();
        let deadline = started + SHUTDOWN_GRACE;
        let engine_deadline = started + ENGINE_SHUTDOWN_GRACE;
        // 1. Sinalizar todos os cancelamentos primeiro.
        let probe = inner.probe_tasks.begin_shutdown();
        let play = inner.play_tasks.begin_shutdown();
        let exports = inner.export_tasks.begin_shutdown();
        let updates = inner.puzzle_updates.begin_shutdown();
        for task in probe.iter().chain(&play).chain(&exports).chain(&updates) {
            task.signal_cancel();
        }
        // Fechar todas as mailboxes já: cada ator drena o que foi admitido e
        // encerra em paralelo, inclusive o teardown das sessões, que assim
        // não disputa o prazo com uma tarefa de motor que demore a parar.
        inner.imports.close();
        inner.exports.close();
        inner.files.close();
        inner.history.close();
        inner.puzzles.close();
        inner.sessions.close();
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        // 2. Aguardar em paralelo: tarefas de motor (partida/sonda) até
        // `ENGINE_SHUTDOWN_GRACE` — o lease só é liberado após o teardown —
        // e exportações dentro do prazo global para trabalho não-motor.
        // Tarefas que estourarem o prazo são descartadas pelo
        // `shutdown_timeout` final; o `Drop` de cada porta mata o processo
        // de forma síncrona, sem deixar órfãos.
        runtime.block_on(async move {
            let standby = inner.standby.clone();
            let engine = async move {
                for task in probe.into_iter().chain(play) {
                    task.await_task().await;
                }
                // Play jobs park their engine on completion: terminate it
                // only after every job handed its process back.
                standby.close().await;
            };
            let export_tasks = async move {
                for task in exports {
                    task.await_task().await;
                }
            };
            let puzzle_updates = async move {
                for task in updates {
                    task.await_task().await;
                }
            };
            let _ = tokio::join!(
                tokio::time::timeout(ENGINE_SHUTDOWN_GRACE, engine),
                tokio::time::timeout(SHUTDOWN_GRACE, export_tasks),
                tokio::time::timeout(PUZZLE_UPDATE_GRACE, puzzle_updates)
            );
        });
        // 3. Aguardar os atores na ordem importações/exportações/arquivos/
        // histórico/puzzles/sessões. Atores não-motor respeitam o restante do prazo
        // global; o ator de sessões (o teardown do motor) respeita
        // `ENGINE_SHUTDOWN_GRACE`. Suas mailboxes já foram fechadas no
        // passo 1, então o teardown das sessões correu em paralelo.
        let actors = std::mem::take(&mut self.actors);
        let last = actors.len().saturating_sub(1);
        for (index, actor) in actors.into_iter().enumerate() {
            let remaining = if index == last {
                engine_deadline
            } else {
                deadline
            }
            .saturating_duration_since(Instant::now());
            // O prazo é criado dentro do bloco: `tokio::time` exige o
            // contexto do runtime ao construir o futuro.
            runtime.block_on(async move {
                let _ = tokio::time::timeout(remaining, actor).await;
            });
        }
        // 4. Encerrar o runtime explicitamente dentro do prazo restante:
        // um `spawn_blocking` travado em I/O não prende o drop.
        let remaining = deadline.saturating_duration_since(Instant::now());
        runtime.shutdown_timeout(remaining);
    }
}
