use engineroom_application::{
    db::mode::Mode,
    review::{core, engine::*, types::ReviewErrorCode},
};
use engineroom_uci::native_engine::NativeEngineFactory;
use std::time::Duration;
use tokio::sync::watch;
fn cancel() -> (watch::Sender<bool>, Cancellation) {
    let (tx, closed) = watch::channel(false);
    (
        tx,
        Cancellation {
            closed,
            revision: None,
        },
    )
}

/// Executar scripts recém-escritos em paralelo pode falhar com
/// `ETXTBSY` transitório neste ambiente; repetir o spawn é seguro (a
/// aquisição só devolve portas após spawned com sucesso).
#[cfg(unix)]
async fn acquire_with_retry(
    factory: &NativeEngineFactory,
    cancel: &Cancellation,
) -> Box<dyn EnginePort> {
    for _ in 0..200 {
        if let Ok(port) = factory.acquire(cancel).await {
            return port;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("spawn fixture após tentativas");
}

#[cfg(unix)]
async fn acquire_pool_with_retry(
    factory: &NativeEngineFactory,
    count: usize,
    cancel: &Cancellation,
) -> Vec<Box<dyn EnginePort>> {
    for _ in 0..200 {
        if let Ok(ports) = factory.acquire_pool(count, cancel).await {
            return ports;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("spawn pool após tentativas");
}

// Explicit integration run: ENGINE_ROOM_STOCKFISH=/path/to/stockfish cargo test -p
// engineroom-uci real_native_stockfish -- --ignored
#[tokio::test]
#[ignore = "requires ENGINE_ROOM_STOCKFISH pointing to a real Stockfish executable"]
async fn real_native_stockfish_search_and_exclusive_pool_teardown() {
    let path = std::env::var_os("ENGINE_ROOM_STOCKFISH")
        .expect("set ENGINE_ROOM_STOCKFISH to an executable Stockfish path");
    let factory = NativeEngineFactory::new(path.into());
    let (_sender, cancel) = cancel();
    let mut ports = factory.acquire_pool(2, &cancel).await.expect("spawn pool");
    for port in &mut ports {
        configure(port.as_mut(), Some(1), Some(16), 1, &cancel)
            .await
            .expect("configure Stockfish");
        let fen = core::fen(&shakmaty::Chess::default());
        let result = evaluate(port.as_mut(), &fen, Mode::Depth, 4, 10000, &cancel)
            .await
            .expect("search position");
        assert!(result.depth >= 4);
        assert!(!result.pv.is_empty());
    }
    ports[0].shutdown().await;
    assert!(
        tokio::time::timeout(Duration::from_millis(30), factory.acquire(&cancel))
            .await
            .is_err()
    );
    ports[1].shutdown().await;
    let mut next = factory
        .acquire(&cancel)
        .await
        .expect("lease released after both exits");
    next.shutdown().await;
}

#[tokio::test]
async fn closed_cancellation_senders_do_not_cancel_an_active_request() {
    let (sender, cancel) = cancel();
    drop(sender);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), cancel.cancelled())
            .await
            .is_err()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn native_transport_frames_partial_output_and_drains_stderr() {
    use std::os::unix::fs::PermissionsExt;
    let path =
        std::env::temp_dir().join(format!("engineroom-engine-fixture-{}", std::process::id()));
    std::fs::write(&path, "#!/bin/sh\nprintf partial\nsleep 0.05\nprintf ' line\\n'\ni=0; while [ $i -lt 10000 ]; do printf 'diagnostic output\\n' >&2; i=$((i+1)); done\nprintf 'readyok\\n'\nwhile read line; do :; done\n").expect("write engine fixture");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
        .expect("make fixture executable");
    let factory = NativeEngineFactory::new(path.clone());
    let (_sender, cancel) = cancel();
    let mut port = acquire_with_retry(&factory, &cancel).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), port.next())
            .await
            .expect("partial line timeout")
            .expect("partial line"),
        "partial line"
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), port.next())
            .await
            .expect("stderr blocked process")
            .expect("ready line"),
        "readyok"
    );
    port.shutdown().await;
    std::fs::remove_file(path).expect("remove fixture");
}

#[cfg(unix)]
#[tokio::test]
async fn blocked_stdin_times_out_and_cancels_without_blocking_runtime() {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::temp_dir().join(format!("engineroom-blocked-{}", std::process::id()));
    std::fs::write(&path, "#!/bin/sh\nexec sleep 60\n").expect("write fixture");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("chmod fixture");
    let factory = NativeEngineFactory::new(path.clone());
    let (sender, cancellation) = cancel();
    let mut ports = acquire_pool_with_retry(&factory, 2, &cancellation).await;
    let command = "x".repeat(4 * 1024 * 1024);
    let error = ask(ports[0].as_mut(), &command, "readyok", 30, &cancellation)
        .await
        .expect_err("blocked write must time out");
    assert_eq!(error.code, ReviewErrorCode::EngineTimeout);
    let trigger = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        sender.send(true).expect("cancel");
    });
    let error = ask(ports[1].as_mut(), &command, "readyok", 3000, &cancellation)
        .await
        .expect_err("blocked write must cancel");
    assert_eq!(error.code, ReviewErrorCode::Cancelled);
    trigger.await.expect("cancellation task");
    let (_sender, fresh) = cancel();
    ports[0].shutdown().await;
    assert!(
        tokio::time::timeout(Duration::from_millis(30), factory.acquire(&fresh))
            .await
            .is_err(),
        "remaining child retains pool lease"
    );
    // Poll teardown once, then abandon its waiter. The spawned reaper keeps
    // ownership of the process and lease until wait completes.
    let mut shutdown = ports[1].shutdown();
    std::future::poll_fn(|cx| {
        let _ = shutdown.as_mut().poll(cx);
        std::task::Poll::Ready(())
    })
    .await;
    drop(shutdown);
    drop(ports);
    let mut next = tokio::time::timeout(Duration::from_secs(2), factory.acquire(&fresh))
        .await
        .expect("lease released")
        .expect("spawn after cleanup");
    next.shutdown().await;
    std::fs::remove_file(path).expect("remove fixture");
}

#[cfg(all(unix, target_os = "linux"))]
fn process_alive(pid: u32) -> bool {
    // Um zumbi ainda tem /proc/<pid>: só conta como encerrado depois de
    // colhido, como exige o lease.
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(all(unix, target_os = "linux"))]
fn fake_engine_ignoring_stdin(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "engineroom-fake-engine-{tag}-{}-{stamp}",
        std::process::id()
    ));
    let pid_file = path.with_extension("pid");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$$\" > '{}'\nexec sleep 60\n",
            pid_file.display()
        ),
    )
    .expect("write fake engine");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
        .expect("make fake engine executable");
    (path, pid_file)
}

#[cfg(all(unix, target_os = "linux"))]
fn read_pid_file(pid_file: &std::path::Path) -> u32 {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = std::fs::read_to_string(pid_file)
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            return pid;
        }
        assert!(std::time::Instant::now() < deadline, "fake engine pidfile");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(all(unix, target_os = "linux"))]
fn assert_process_dies(pid: u32) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while process_alive(pid) {
        assert!(
            std::time::Instant::now() < deadline,
            "processo {pid} sobreviveu ao drop"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(all(unix, target_os = "linux"))]
#[tokio::test]
async fn dropping_without_shutdown_kills_and_reaps_the_process() {
    let (path, pid_file) = fake_engine_ignoring_stdin("drop");
    let factory = NativeEngineFactory::new(path.clone());
    let (_sender, cancel) = cancel();
    let port = acquire_with_retry(&factory, &cancel).await;
    let pid = read_pid_file(&pid_file);
    assert!(process_alive(pid), "fake engine should be running");
    // Sem shutdown(): o Drop mata síncrono e o reaper colhe o processo.
    drop(port);
    assert_process_dies(pid);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&pid_file);
}

#[cfg(all(unix, target_os = "linux"))]
#[test]
fn dropping_without_runtime_still_kills_the_process() {
    let (path, pid_file) = fake_engine_ignoring_stdin("drop-no-runtime");
    let factory = NativeEngineFactory::new(path.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime");
    let (_sender, cancel) = cancel();
    let port = runtime.block_on(acquire_with_retry(&factory, &cancel));
    let pid = read_pid_file(&pid_file);
    assert!(process_alive(pid), "fake engine should be running");
    drop(runtime);
    // Fora de qualquer runtime: start_kill síncrono no Drop mata o
    // processo, mesmo sem reaper assíncrono.
    drop(port);
    assert_process_dies(pid);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&pid_file);
}

#[tokio::test]
#[ignore = "requires ENGINE_ROOM_STOCKFISH pointing to a real Stockfish executable"]
async fn real_native_stockfish_checkpoint_precedes_completion_and_cancel_releases_lease() {
    let path = std::env::var_os("ENGINE_ROOM_STOCKFISH")
        .expect("set ENGINE_ROOM_STOCKFISH to an executable Stockfish path");
    let factory = NativeEngineFactory::new(path.into());
    let (close, active) = cancel();
    let mut port = factory.acquire(&active).await.expect("spawn Stockfish");
    configure(port.as_mut(), Some(1), Some(16), 3, &active)
        .await
        .expect("configure Stockfish");
    let fen = core::fen(&shakmaty::Chess::default());
    let (publish, mut observed) = SearchCheckpoints::channel(3);
    let result = {
        let search =
            evaluate_with_checkpoints(port.as_mut(), &fen, None, 15_000, 20_000, &active, publish);
        tokio::pin!(search);
        tokio::select! {
            biased;
            result = &mut search => panic!("search completed before observing a checkpoint: {result:?}"),
            changed = tokio::time::timeout(Duration::from_secs(5), observed.changed()) => {
                changed.expect("Stockfish checkpoint deadline").expect("active checkpoint channel");
            }
        }
        {
            let latest = observed.borrow_and_update();
            let checkpoint = latest.as_ref().expect("completed MultiPV iteration");
            assert!(checkpoint.time_ms.is_some());
            assert!(checkpoint.nodes.is_some_and(|nodes| nodes > 0));
            assert_eq!(checkpoint.lines.len(), 3);
            for (index, line) in checkpoint.lines.iter().enumerate() {
                assert_eq!(line.multipv as usize, index + 1);
                assert_eq!(line.depth, Some(checkpoint.depth));
            }
        }
        close.send_replace(true);
        search.await
    };
    assert_eq!(result.unwrap_err().code, ReviewErrorCode::Cancelled);
    let (_close, fresh) = cancel();
    let probe = tokio::time::timeout(Duration::from_millis(30), factory.acquire(&fresh)).await;
    assert!(
        probe.is_err(),
        "acquiring must time out while the cancelled search still owns its child and lease"
    );
    port.shutdown().await;
    let mut next = tokio::time::timeout(Duration::from_secs(5), factory.acquire(&fresh))
        .await
        .expect("release lease after shutdown")
        .expect("spawn after cancellation");
    next.shutdown().await;
}
