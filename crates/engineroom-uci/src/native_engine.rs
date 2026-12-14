//! Native UCI processes with an exclusive lease shared by reviews and probes.
use engineroom_application::review::{
    engine::{Cancellation, EngineFactory, EnginePort, Task},
    types::{Result, ReviewError, ReviewErrorCode},
};
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{OwnedSemaphorePermit, Semaphore},
};

/// Prazo do `wait()` no encerramento explícito: ao estourar, o processo já
/// recebeu `start_kill` e um reaper destacado retém o permit até colhê-lo.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);
/// Polling limitado para colher, sem runtime, um processo já morto no `Drop`.
const DROP_REAP_POLLS: u32 = 100;
const DROP_REAP_INTERVAL: Duration = Duration::from_millis(10);

/// Factory bound to a shell-resolved executable path and one shared lease.
#[derive(Clone)]
pub struct NativeEngineFactory {
    path: PathBuf,
    permit: Arc<Semaphore>,
}
impl NativeEngineFactory {
    pub fn new(path: PathBuf) -> Self {
        Self::with_concurrency(path, 1)
    }

    /// Bounds concurrent owners; each group holds its slot through process teardown.
    pub fn with_concurrency(path: PathBuf, groups: usize) -> Self {
        Self {
            path,
            permit: Arc::new(Semaphore::new(groups.clamp(1, 2))),
        }
    }
}
struct NativeEngine {
    child: Option<Child>,
    stdin: ChildStdin,
    command_buffer: Vec<u8>,
    lines: Lines<BufReader<ChildStdout>>,
    permit: Option<Arc<OwnedSemaphorePermit>>,
}
impl EngineFactory for NativeEngineFactory {
    fn artifact_signature(&self) -> Task<'_, Result<Option<String>>> {
        let path = self.path.clone();
        Box::pin(async move {
            let result = tokio::task::spawn_blocking(move || {
                let file = std::fs::File::open(&path)?;
                let mut hasher = blake3::Hasher::new();
                hasher.update_reader(file)?;
                Ok::<_, std::io::Error>(hasher.finalize().to_hex().to_string())
            })
            .await
            .map_err(|error| {
                ReviewError::new(ReviewErrorCode::EngineSpawn, "engine.signature", error)
            })?;
            result.map(Some).map_err(|error| {
                ReviewError::new(
                    ReviewErrorCode::EngineSpawn,
                    "engine.signature",
                    format!(
                        "Stockfish indisponível em '{}': {error}",
                        self.path.display()
                    ),
                )
            })
        })
    }

    fn acquire<'a>(&'a self, cancel: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        Box::pin(async move {
            self.acquire_pool(1, cancel).await?.pop().ok_or_else(|| {
                ReviewError::new(
                    ReviewErrorCode::EngineSpawn,
                    "engine.acquire",
                    "Pool vazio.",
                )
            })
        })
    }
    fn acquire_pool<'a>(
        &'a self,
        count: usize,
        cancel: &'a Cancellation,
    ) -> Task<'a, Result<Vec<Box<dyn EnginePort>>>> {
        Box::pin(async move {
            cancel.check()?;
            let permit = tokio::select! { _ = cancel.cancelled() => return Err(ReviewError::cancelled()), p = self.permit.clone().acquire_owned() => p.map_err(|e| ReviewError::new(ReviewErrorCode::EngineSpawn, "engine.acquire", e))? };
            let permit = Arc::new(permit);
            let mut ports: Vec<Box<dyn EnginePort>> = Vec::new();
            for _ in 0..count.max(1) {
                let spawned = cancel
                    .check()
                    .and_then(|()| spawn(&self.path, permit.clone()));
                match spawned {
                    Ok(port) => ports.push(Box::new(port)),
                    Err(error) => {
                        for port in &mut ports {
                            port.shutdown().await;
                        }
                        return Err(error);
                    }
                }
            }
            if let Err(error) = cancel.check() {
                for port in &mut ports {
                    port.shutdown().await;
                }
                return Err(error);
            }
            Ok(ports)
        })
    }
}
fn spawn(path: &PathBuf, permit: Arc<OwnedSemaphorePermit>) -> Result<NativeEngine> {
    let mut child = Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // Backstop: se o `Child` for descartado sem `wait`, o Tokio mata
        // o processo em vez de deixá-lo órfão.
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ReviewError::new(
                    ReviewErrorCode::EngineSpawn,
                    "engine.spawn",
                    format!(
                        "Stockfish não encontrado em '{}'. Defina ENGINE_ROOM_STOCKFISH ou coloque o binário em resources/stockfish.",
                        path.display()
                    ),
                )
            } else {
                ReviewError::with_source(ReviewErrorCode::EngineSpawn, "engine.spawn", e)
            }
        })?;
    let stdin = child.stdin.take().ok_or_else(|| {
        ReviewError::new(
            ReviewErrorCode::EngineSpawn,
            "engine.spawn",
            "stdin unavailable",
        )
    })?;
    let stdout = child.stdout.take().ok_or_else(|| {
        ReviewError::new(
            ReviewErrorCode::EngineSpawn,
            "engine.spawn",
            "stdout unavailable",
        )
    })?;
    let lines = BufReader::new(stdout).lines();
    Ok(NativeEngine {
        child: Some(child),
        stdin,
        command_buffer: Vec::new(),
        lines,
        permit: Some(permit),
    })
}
impl Drop for NativeEngine {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let permit = self.permit.take();
            // Mata síncrono e imediatamente: um `tokio::spawn` destacado
            // pode nunca rodar se o runtime estiver caindo (processo
            // órfão) ou entrar em panic sem runtime.
            let _ = child.start_kill();
            match tokio::runtime::Handle::try_current() {
                Ok(handle) => {
                    handle.spawn(async move {
                        let _ = child.wait().await;
                        drop(permit);
                    });
                }
                Err(_) => {
                    // Sem runtime não há `wait` assíncrono: colhe o processo
                    // morto por polling limitado (SIGKILL encerra em
                    // milissegundos) antes de liberar o permit; o
                    // `kill_on_drop` continua como backstop.
                    for _ in 0..DROP_REAP_POLLS {
                        if !matches!(child.try_wait(), Ok(None)) {
                            break;
                        }
                        std::thread::sleep(DROP_REAP_INTERVAL);
                    }
                    drop(permit);
                }
            }
        }
    }
}
impl EnginePort for NativeEngine {
    fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, Result<()>> {
        Box::pin(async move {
            self.command_buffer.clear();
            self.command_buffer.extend_from_slice(command.as_bytes());
            self.command_buffer.push(b'\n');
            self.stdin
                .write_all(&self.command_buffer)
                .await
                .map_err(|e| {
                    ReviewError::with_source(ReviewErrorCode::EngineCommand, "engine.send", e)
                })
        })
    }
    fn next(&mut self) -> Task<'_, Result<String>> {
        Box::pin(async move {
            self.lines
                .next_line()
                .await
                .map_err(|e| {
                    ReviewError::with_source(ReviewErrorCode::EngineExited, "engine.read", e)
                })?
                .ok_or_else(|| {
                    ReviewError::new(
                        ReviewErrorCode::EngineExited,
                        "engine.read",
                        "stdout da engine fechado.",
                    )
                })
        })
    }
    fn shutdown(&mut self) -> Task<'_, ()> {
        Box::pin(async move {
            if let Some(mut child) = self.child.take() {
                let permit = self.permit.take();
                let _ = child.start_kill();
                match tokio::time::timeout(SHUTDOWN_WAIT, child.wait()).await {
                    // Processo colhido: só agora o permit é liberado.
                    Ok(_) => drop(permit),
                    Err(_) => {
                        // O prazo estourou apesar do kill: registra e
                        // mantém child + permit num reaper destacado até
                        // o processo ser colhido. O lease nunca é
                        // liberado antes disso.
                        eprintln!(
                            "teardown do motor excedeu {SHUTDOWN_WAIT:?}; \
                             o reaper aguarda a coleta do processo"
                        );
                        tokio::spawn(async move {
                            let _ = child.wait().await;
                            drop(permit);
                        });
                    }
                }
            }
            self.permit.take();
        })
    }
}
