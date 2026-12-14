//! Native playback of the same move sounds used by the web interface.
//!
//! One worker thread owns the output device and the decoded clips for the
//! whole session. The UI thread only enqueues requests with `try_send`, so a
//! slow or missing device never blocks navigation, and dropping [`Audio`]
//! stops the worker and closes the device quietly.
use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

use rodio::{CpalError, CpalErrorKind, Source, buffer::SamplesBuffer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Move,
    Capture,
}

/// Selects the destination mainline move when navigation advances.
pub fn forward_sound(
    previous_ply: usize,
    current_ply: usize,
    san: Option<&str>,
    enabled: bool,
) -> Option<Sound> {
    if !enabled || current_ply <= previous_ply {
        return None;
    }
    san.map(|san| {
        if san.contains('x') {
            Sound::Capture
        } else {
            Sound::Move
        }
    })
}

/// Linear gain for a preference volume; `None` when nothing should play.
fn gain(volume: f32) -> Option<f32> {
    (volume.is_finite() && volume > 0.0).then(|| volume.min(1.0))
}

/// Requests waiting for the worker; extra rapid presses are dropped.
const QUEUE: usize = 8;
/// Minimum wait before reopening a device that failed to open.
const RETRY: Duration = Duration::from_secs(5);

/// Output device and clips used by the worker thread.
trait Backend {
    /// Opens the output, or keeps the one already open; false when unavailable.
    fn ensure_open(&mut self) -> bool;
    fn play(&mut self, sound: Sound, gain: f32);
}

/// The session's sound service, started on the first sound.
#[derive(Default)]
pub struct Audio {
    worker: Option<Worker>,
}

struct Worker {
    requests: SyncSender<(Sound, f32)>,
    stopping: Arc<AtomicBool>,
    done: Receiver<()>,
}

impl Worker {
    fn spawn<B: Backend + 'static>(
        make: impl FnOnce() -> B + Send + 'static,
        retry: Duration,
    ) -> Option<Self> {
        let (requests, inbox) = mpsc::sync_channel(QUEUE);
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let (finished, done) = mpsc::channel();
        thread::Builder::new()
            .name("engineroom-audio".into())
            .spawn(move || {
                serve(make(), &inbox, retry, &stop, Instant::now);
                let _ = finished.send(());
            })
            .ok()
            .map(|_| Self {
                requests,
                stopping,
                done,
            })
    }
    fn stop(self) {
        self.stopping.store(true, Ordering::Release);
        drop(self.requests);
        // A native driver may hang while opening or releasing the device.
        // Wait for backend teardown only. A stuck worker exits when the driver returns.
        let _ = self.done.recv_timeout(Duration::from_millis(250));
    }
}

impl Audio {
    /// Enqueues a sound without waiting for the device or the decoder.
    pub fn play(&mut self, sound: Sound, volume: f32) {
        self.play_with(sound, volume, Rodio::default, RETRY);
    }
    fn play_with<B: Backend + 'static>(
        &mut self,
        sound: Sound,
        volume: f32,
        make: impl FnOnce() -> B + Send + 'static,
        retry: Duration,
    ) {
        let Some(gain) = gain(volume) else {
            return;
        };
        if self.worker.is_none() {
            self.worker = Worker::spawn(make, retry);
        }
        let Some(worker) = &self.worker else {
            return;
        };
        if let Err(TrySendError::Disconnected(_)) = worker.requests.try_send((sound, gain)) {
            // The worker ended (for instance after a panic); start over next time.
            if let Some(worker) = self.worker.take() {
                worker.stop();
            }
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop();
        }
    }
}

/// Discard pending sounds on shutdown, including one waiting for the driver.
fn serve<B: Backend>(
    mut backend: B,
    inbox: &Receiver<(Sound, f32)>,
    retry: Duration,
    stopping: &AtomicBool,
    mut now: impl FnMut() -> Instant,
) {
    let mut failed_at: Option<Instant> = None;
    while let Ok((sound, gain)) = inbox.recv() {
        if stopping.load(Ordering::Acquire) {
            break;
        }
        if failed_at.is_some_and(|at| now().duration_since(at) < retry) {
            continue;
        }
        if backend.ensure_open() {
            if stopping.load(Ordering::Acquire) {
                break;
            }
            failed_at = None;
            backend.play(sound, gain);
        } else {
            failed_at = Some(now());
        }
    }
}

/// Embedded clips decoded once, so each sound is a cheap buffer clone.
struct Clips {
    move_: SamplesBuffer,
    capture: SamplesBuffer,
}

impl Clips {
    fn decode() -> Option<Self> {
        fn clip(bytes: &'static [u8]) -> Option<SamplesBuffer> {
            rodio::Decoder::new(Cursor::new(bytes))
                .ok()
                .map(Source::record)
        }
        Some(Self {
            move_: clip(include_bytes!("../../../assets/sounds/Move.mp3"))?,
            capture: clip(include_bytes!("../../../assets/sounds/Capture.mp3"))?,
        })
    }
    fn get(&self, sound: Sound) -> &SamplesBuffer {
        match sound {
            Sound::Move => &self.move_,
            Sound::Capture => &self.capture,
        }
    }
}

/// Whether a stream error means the output must be reopened.
///
/// The sink follows the system default output through the stream's own
/// notifications: WASAPI invalidates a default-device stream when the default
/// changes (reopening reaches the new one), CoreAudio reroutes it in place and
/// reports `DeviceChanged`, and on Linux the sound server moves the ALSA
/// `default` stream. Glitches and refused real-time priority keep playing.
fn stream_lost(kind: CpalErrorKind) -> bool {
    !matches!(
        kind,
        CpalErrorKind::DeviceChanged | CpalErrorKind::Xrun | CpalErrorKind::RealtimeDenied
    )
}

#[derive(Default)]
struct Rodio {
    clips: Option<Clips>,
    sink: Option<rodio::MixerDeviceSink>,
    /// Set by the stream's error callback; the sink is reopened on next use.
    lost: Arc<AtomicBool>,
}

impl Rodio {
    fn open(&mut self) -> Option<rodio::MixerDeviceSink> {
        // Every configuration of the default output uses this callback.
        // Never route to an unrelated output if the selected one fails.
        self.lost = Arc::new(AtomicBool::new(false));
        let lost = Arc::clone(&self.lost);
        let mut sink = rodio::DeviceSinkBuilder::from_default_device()
            .and_then(|builder| {
                builder
                    .with_error_callback(move |error: CpalError| {
                        if stream_lost(error.kind()) {
                            lost.store(true, Ordering::Relaxed);
                        }
                    })
                    .open_sink_or_fallback()
            })
            .ok()?;
        // Closing is expected (shutdown or a lost device), not worth a log line.
        sink.log_on_drop(false);
        Some(sink)
    }
}

impl Backend for Rodio {
    fn ensure_open(&mut self) -> bool {
        if self.clips.is_none() {
            self.clips = Clips::decode();
        }
        if self.lost.swap(false, Ordering::Relaxed) {
            self.sink = None;
        }
        if self.sink.is_none() {
            self.sink = self.open();
        }
        self.clips.is_some() && self.sink.is_some()
    }
    fn play(&mut self, sound: Sound, gain: f32) {
        if let (Some(sink), Some(clips)) = (&self.sink, &self.clips) {
            sink.mixer().add(clips.get(sound).clone().amplify(gain));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn only_forward_navigation_plays_destination_move() {
        assert_eq!(
            forward_sound(2, 5, Some("exd5+"), true),
            Some(Sound::Capture)
        );
        assert_eq!(forward_sound(2, 3, Some("O-O"), true), Some(Sound::Move));
        assert_eq!(forward_sound(3, 2, Some("Nf3"), true), None);
        assert_eq!(forward_sound(2, 2, Some("Nf3"), true), None);
        assert_eq!(forward_sound(2, 3, Some("Nf3"), false), None);
        assert_eq!(forward_sound(2, 3, None, true), None);
    }

    #[test]
    #[ignore = "opens the default audio output device"]
    fn real_device_plays_and_closes_quietly() {
        let mut backend = Rodio::default();
        if !backend.ensure_open() {
            eprintln!("no audio output device; skipped");
            return;
        }
        backend.play(Sound::Move, 0.05);
        assert!(backend.ensure_open(), "the open device is reused");
        let old = backend.lost.clone();
        old.store(true, Ordering::Relaxed);
        assert!(backend.ensure_open(), "a lost device is reopened");
        assert!(!Arc::ptr_eq(&old, &backend.lost));
        drop(backend);
    }

    #[test]
    fn only_errors_that_end_the_stream_reopen_the_output() {
        // WASAPI reports a new default output as an invalidated stream.
        assert!(stream_lost(CpalErrorKind::StreamInvalidated));
        assert!(stream_lost(CpalErrorKind::DeviceNotAvailable));
        assert!(stream_lost(CpalErrorKind::HostUnavailable));
        // Rerouted in place, or still playing: keep the open sink.
        assert!(!stream_lost(CpalErrorKind::DeviceChanged));
        assert!(!stream_lost(CpalErrorKind::Xrun));
        assert!(!stream_lost(CpalErrorKind::RealtimeDenied));
    }

    #[test]
    fn volume_is_kept_linear_and_clamped() {
        assert_eq!(gain(0.35), Some(0.35));
        assert_eq!(gain(1.7), Some(1.0));
        assert_eq!(gain(0.0), None);
        assert_eq!(gain(-0.2), None);
        assert_eq!(gain(f32::NAN), None);
        assert_eq!(gain(f32::INFINITY), None);
    }

    #[test]
    fn embedded_clips_decode_once_into_reusable_buffers() {
        let clips = Clips::decode().expect("embedded sounds decode");
        for sound in [Sound::Move, Sound::Capture] {
            let clip = clips.get(sound);
            assert!(clip.clone().count() > 0, "{sound:?} has samples");
            assert_eq!(clip.clone().count(), clip.clone().count());
        }
    }

    #[derive(Default)]
    struct Log {
        opens: usize,
        played: Vec<(Sound, f32)>,
        dropped: bool,
    }

    struct Fake {
        log: Arc<Mutex<Log>>,
        available: Arc<AtomicBool>,
        open: bool,
    }

    impl Backend for Fake {
        fn ensure_open(&mut self) -> bool {
            if !self.open {
                self.log.lock().unwrap().opens += 1;
                self.open = self.available.load(Ordering::SeqCst);
            }
            self.open
        }
        fn play(&mut self, sound: Sound, gain: f32) {
            self.log.lock().unwrap().played.push((sound, gain));
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.log.lock().unwrap().dropped = true;
        }
    }

    fn fake(available: bool) -> (Arc<Mutex<Log>>, Arc<AtomicBool>, impl Fn() -> Fake + Clone) {
        let log = Arc::new(Mutex::new(Log::default()));
        let available = Arc::new(AtomicBool::new(available));
        let make = {
            let (log, available) = (Arc::clone(&log), Arc::clone(&available));
            move || Fake {
                log: Arc::clone(&log),
                available: Arc::clone(&available),
                open: false,
            }
        };
        (log, available, make)
    }

    #[test]
    fn one_worker_and_one_device_serve_every_sound_until_drop() {
        let (log, _, make) = fake(true);
        let mut audio = Audio::default();
        audio.play_with(Sound::Move, 0.5, make.clone(), RETRY);
        audio.play_with(Sound::Capture, 2.0, make.clone(), RETRY);
        audio.play_with(Sound::Move, 0.0, make, RETRY);
        let deadline = Instant::now() + Duration::from_secs(2);
        while log.lock().unwrap().played.len() < 2 {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        drop(audio);
        let log = log.lock().unwrap();
        assert_eq!(log.opens, 1, "the device is opened once and reused");
        assert_eq!(
            log.played,
            vec![(Sound::Move, 0.5), (Sound::Capture, 1.0)],
            "muted requests never reach the worker"
        );
        assert!(log.dropped, "dropping Audio waits for device teardown");
    }

    #[test]
    fn muted_sound_starts_no_worker() {
        let (log, _, make) = fake(true);
        let mut audio = Audio::default();
        audio.play_with(Sound::Move, 0.0, make, RETRY);
        assert!(audio.worker.is_none());
        drop(audio);
        assert_eq!(log.lock().unwrap().opens, 0);
    }

    #[test]
    fn unavailable_device_is_skipped_and_retried_later() {
        let (log, available, make) = fake(false);
        let (requests, inbox) = mpsc::sync_channel(QUEUE);
        for _ in 0..3 {
            requests.send((Sound::Move, 1.0)).unwrap();
        }
        drop(requests);
        let start = Instant::now();
        let mut times = [start, start + RETRY / 2, start + RETRY].into_iter();
        serve(make(), &inbox, RETRY, &AtomicBool::new(false), || {
            available.store(true, Ordering::SeqCst);
            times.next().unwrap()
        });
        let log = log.lock().unwrap();
        assert_eq!(log.opens, 2);
        assert_eq!(log.played, vec![(Sound::Move, 1.0)]);
    }

    #[test]
    fn shutdown_does_not_wait_forever_or_play_pending_sounds() {
        struct Blocked(mpsc::Sender<()>, Receiver<()>, mpsc::Sender<()>);
        impl Backend for Blocked {
            fn ensure_open(&mut self) -> bool {
                self.0.send(()).unwrap();
                self.1.recv().unwrap();
                true
            }
            fn play(&mut self, _: Sound, _: f32) {
                self.2.send(()).unwrap();
            }
        }
        let (entered, ready) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let (played, events) = mpsc::channel();
        let worker = Worker::spawn(move || Blocked(entered, blocked, played), RETRY).unwrap();
        worker.requests.send((Sound::Move, 1.0)).unwrap();
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.requests.send((Sound::Capture, 1.0)).unwrap();
        let (finished, done) = mpsc::channel();
        thread::spawn(move || {
            worker.stop();
            let _ = finished.send(());
        });
        let result = done.recv_timeout(Duration::from_secs(2));
        release.send(()).unwrap();
        result.unwrap();
        assert_eq!(
            events.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn a_full_queue_drops_sounds_instead_of_blocking() {
        struct Stuck(Arc<(Mutex<bool>, std::sync::Condvar)>);
        impl Backend for Stuck {
            fn ensure_open(&mut self) -> bool {
                let (lock, ready) = &*self.0;
                let mut go = lock.lock().unwrap();
                while !*go {
                    go = ready.wait(go).unwrap();
                }
                true
            }
            fn play(&mut self, _: Sound, _: f32) {}
        }
        let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let mut audio = Audio::default();
        let started = Instant::now();
        for _ in 0..(QUEUE * 4) {
            let gate = Arc::clone(&gate);
            audio.play_with(Sound::Move, 1.0, move || Stuck(gate), RETRY);
        }
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "play never waits"
        );
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        drop(audio);
    }
}
