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
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rodio::{Source, buffer::SamplesBuffer};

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
    thread: JoinHandle<()>,
}

impl Worker {
    fn spawn<B: Backend + 'static>(
        make: impl FnOnce() -> B + Send + 'static,
        retry: Duration,
    ) -> Option<Self> {
        let (requests, inbox) = mpsc::sync_channel(QUEUE);
        thread::Builder::new()
            .name("engineroom-audio".into())
            .spawn(move || serve(make(), &inbox, retry))
            .ok()
            .map(|thread| Self { requests, thread })
    }
    fn stop(self) {
        drop(self.requests);
        let _ = self.thread.join();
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

/// Plays requests until every sender is gone; then the backend drops quietly.
fn serve<B: Backend>(mut backend: B, inbox: &Receiver<(Sound, f32)>, retry: Duration) {
    let mut failed_at: Option<Instant> = None;
    while let Ok((sound, gain)) = inbox.recv() {
        if failed_at.is_some_and(|at| at.elapsed() < retry) {
            continue;
        }
        if backend.ensure_open() {
            failed_at = None;
            backend.play(sound, gain);
        } else {
            failed_at = Some(Instant::now());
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

#[derive(Default)]
struct Rodio {
    clips: Option<Clips>,
    sink: Option<rodio::MixerDeviceSink>,
    /// Set by the stream's error callback; the sink is reopened on next use.
    lost: Arc<AtomicBool>,
}

impl Rodio {
    fn open(&self) -> Option<rodio::MixerDeviceSink> {
        let lost = Arc::clone(&self.lost);
        let mut sink = rodio::DeviceSinkBuilder::from_default_device()
            .and_then(|builder| {
                builder
                    .with_error_callback(move |_| lost.store(true, Ordering::Relaxed))
                    .open_sink_or_fallback()
            })
            .or_else(|_| rodio::DeviceSinkBuilder::open_default_sink())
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
        drop(backend);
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
        drop(audio);
        let log = log.lock().unwrap();
        assert_eq!(log.opens, 1, "the device is opened once and reused");
        assert_eq!(
            log.played,
            vec![(Sound::Move, 0.5), (Sound::Capture, 1.0)],
            "muted requests never reach the worker"
        );
        assert!(
            log.dropped,
            "dropping Audio joins the worker and closes the device"
        );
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
        serve(make(), &inbox, RETRY);
        assert_eq!(
            log.lock().unwrap().opens,
            1,
            "a failed open is not retried at once"
        );
        assert!(log.lock().unwrap().played.is_empty());

        available.store(true, Ordering::SeqCst);
        let (requests, inbox) = mpsc::sync_channel(QUEUE);
        requests.send((Sound::Move, 1.0)).unwrap();
        requests.send((Sound::Capture, 1.0)).unwrap();
        drop(requests);
        serve(make(), &inbox, Duration::ZERO);
        assert_eq!(log.lock().unwrap().played.len(), 2, "the device recovers");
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
