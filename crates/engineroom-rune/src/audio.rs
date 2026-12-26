//! Native playback of the same move sounds used by the web interface, plus
//! short puzzle cues synthesized in code (no extra assets to ship or license).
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

use std::{f64::consts::TAU, num::NonZero};

use rodio::{CpalError, CpalErrorKind, Sample, Source, buffer::SamplesBuffer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Move,
    Capture,
    /// A puzzle move matched the solution and the line continues.
    Correct,
    /// A puzzle move did not match the solution.
    Wrong,
    /// The last move of a puzzle was found.
    Solved,
    /// A hint was revealed.
    Hint,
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

/// Embedded and synthesized clips built once, so each sound is a cheap buffer clone.
struct Clips {
    move_: SamplesBuffer,
    capture: SamplesBuffer,
    correct: SamplesBuffer,
    wrong: SamplesBuffer,
    solved: SamplesBuffer,
    hint: SamplesBuffer,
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
            correct: synth::render(&synth::CORRECT),
            wrong: synth::render(&synth::WRONG),
            solved: synth::render(&synth::SOLVED),
            hint: synth::render(&synth::HINT),
        })
    }
    fn get(&self, sound: Sound) -> &SamplesBuffer {
        match sound {
            Sound::Move => &self.move_,
            Sound::Capture => &self.capture,
            Sound::Correct => &self.correct,
            Sound::Wrong => &self.wrong,
            Sound::Solved => &self.solved,
            Sound::Hint => &self.hint,
        }
    }
}

/// Small additive synthesizer for the puzzle cues.
///
/// Each cue is a few struck tones: a sine fundamental plus a couple of
/// partials that fade faster, so they sound like soft wood or glass rather
/// than a beep. Every note has a short attack and ends at silence, so cues
/// never click, and the mix is normalized to a peak a little below the
/// recorded move clips so the board stays the loudest thing.
mod synth {
    use super::*;

    pub(super) const RATE: u32 = 44_100;
    /// Peak of every cue before the preference volume is applied.
    pub(super) const PEAK: f64 = 0.42;
    const ATTACK: f64 = 0.004;
    const RELEASE: f64 = 0.012;

    /// Partials as (frequency ratio, relative amplitude, decay multiplier).
    type Timbre = &'static [(f64, f64, f64)];
    /// Mellow marimba-like bar: strong fundamental, a quick fourth partial.
    const WOOD: Timbre = &[(1.0, 1.0, 1.0), (3.98, 0.22, 3.5), (9.1, 0.05, 6.0)];
    /// Soft glass/bell: slightly inharmonic partials that shimmer briefly.
    const GLASS: Timbre = &[(1.0, 1.0, 1.0), (2.76, 0.28, 2.2), (5.4, 0.08, 3.5)];
    /// Muted, felt-like tone with almost no overtones.
    const FELT: Timbre = &[(1.0, 1.0, 1.0), (2.0, 0.12, 2.5)];

    pub(super) struct Note {
        /// Onset in seconds from the start of the cue.
        start: f64,
        freq: f64,
        /// Total length in seconds, including the release.
        len: f64,
        /// Exponential decay rate of the fundamental, per second.
        decay: f64,
        amp: f64,
        /// Pitch bend in semitones over the note (negative droops).
        bend: f64,
        timbre: Timbre,
    }

    const fn note(start: f64, freq: f64, len: f64, decay: f64, amp: f64, timbre: Timbre) -> Note {
        Note {
            start,
            freq,
            len,
            decay,
            amp,
            bend: 0.0,
            timbre,
        }
    }

    // Pitches (Hz), equal temperament around A4 = 440.
    const A4: f64 = 440.0;
    const CS5: f64 = 554.37;
    const E5: f64 = 659.26;
    const A5: f64 = 880.0;
    const E6: f64 = 1318.51;
    const B3: f64 = 246.94;
    const G3: f64 = 196.00;

    /// Rising perfect fourth on wood: quick, affirming, never celebratory.
    pub(super) const CORRECT: [Note; 2] = [
        note(0.0, E5, 0.16, 18.0, 0.75, WOOD),
        note(0.07, A5, 0.26, 12.0, 1.0, WOOD),
    ];

    /// Two low muted taps falling a major third, with a slight droop:
    /// clearly "not that", without a buzzer's sting.
    pub(super) const WRONG: [Note; 2] = [
        Note {
            bend: -0.4,
            ..note(0.0, B3, 0.14, 20.0, 1.0, FELT)
        },
        Note {
            bend: -0.8,
            ..note(0.09, G3, 0.24, 13.0, 0.9, FELT)
        },
    ];

    /// Rising A major arpeggio settling on a glass octave that rings out.
    pub(super) const SOLVED: [Note; 5] = [
        note(0.0, A4, 0.22, 10.0, 0.55, WOOD),
        note(0.075, CS5, 0.22, 10.0, 0.6, WOOD),
        note(0.15, E5, 0.24, 9.0, 0.7, WOOD),
        note(0.225, A5, 0.75, 4.2, 1.0, GLASS),
        note(0.235, E6, 0.65, 5.5, 0.32, GLASS),
    ];

    /// A single quiet glint with a soft echo a fourth below: "look here".
    pub(super) const HINT: [Note; 2] = [
        note(0.0, E6, 0.32, 9.0, 1.0, GLASS),
        note(0.045, A5, 0.26, 11.0, 0.35, GLASS),
    ];

    /// Mono samples of a cue, peak-normalized to [`PEAK`].
    pub(super) fn samples(notes: &[Note]) -> Vec<f64> {
        let rate = f64::from(RATE);
        let end = notes.iter().map(|n| n.start + n.len).fold(0.0, f64::max);
        let mut out = vec![0.0; (end * rate).ceil() as usize + 1];
        for n in notes {
            let first = (n.start * rate).round() as usize;
            let count = (n.len * rate).round() as usize;
            let mut phase = vec![0.0_f64; n.timbre.len()];
            for i in 0..count {
                let t = i as f64 / rate;
                let progress = t / n.len;
                let freq = n.freq * 2f64.powf(n.bend * progress / 12.0);
                let envelope = (t / ATTACK).min(1.0) * ((n.len - t) / RELEASE).clamp(0.0, 1.0);
                let mut value = 0.0;
                for (k, &(ratio, amp, decay)) in n.timbre.iter().enumerate() {
                    let f = freq * ratio;
                    // Partials above Nyquist would alias into harsh tones.
                    if f < rate / 2.2 {
                        value += amp * (-n.decay * decay * t).exp() * phase[k].sin();
                    }
                    phase[k] = (phase[k] + TAU * f / rate) % TAU;
                }
                if let Some(slot) = out.get_mut(first + i) {
                    *slot += n.amp * envelope * value;
                }
            }
        }
        let peak = out.iter().fold(0.0_f64, |m, s| m.max(s.abs()));
        if peak > 0.0 {
            out.iter_mut().for_each(|s| *s *= PEAK / peak);
        }
        out
    }

    pub(super) fn render(notes: &[Note]) -> SamplesBuffer {
        let data: Vec<Sample> = samples(notes).into_iter().map(|s| s as Sample).collect();
        SamplesBuffer::new(
            NonZero::<u16>::MIN,
            NonZero::new(RATE).expect("non-zero rate"),
            data,
        )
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
        for sound in [
            Sound::Move,
            Sound::Capture,
            Sound::Correct,
            Sound::Wrong,
            Sound::Solved,
            Sound::Hint,
        ] {
            let clip = clips.get(sound);
            assert!(clip.clone().count() > 0, "{sound:?} has samples");
            assert_eq!(clip.clone().count(), clip.clone().count());
        }
    }

    #[test]
    fn puzzle_cues_are_short_clickless_and_quieter_than_the_peak() {
        let cues: [(&[synth::Note], f64); 4] = [
            (&synth::CORRECT, 0.35),
            (&synth::WRONG, 0.4),
            (&synth::SOLVED, 1.1),
            (&synth::HINT, 0.4),
        ];
        for (notes, max_len) in cues {
            let samples = synth::samples(notes);
            let len = samples.len() as f64 / f64::from(synth::RATE);
            assert!(len > 0.1 && len <= max_len, "cue lasts {len}s");
            let peak = samples.iter().fold(0.0_f64, |m, s| m.max(s.abs()));
            assert!((peak - synth::PEAK).abs() < 1e-9, "normalized peak {peak}");
            // Starts and ends at silence, so playback never clicks.
            assert!(samples[0].abs() < 1e-3);
            assert!(samples.last().unwrap().abs() < 1e-3);
            // No sample-to-sample jump large enough to be heard as a click.
            let jump = samples
                .windows(2)
                .fold(0.0_f64, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(jump < 0.2, "largest step {jump}");
        }
    }

    #[test]
    fn puzzle_cues_are_distinct_and_match_their_mood() {
        // Energy-weighted mean of the zero-crossing rate approximates pitch.
        fn brightness(notes: &[synth::Note]) -> f64 {
            let s = synth::samples(notes);
            let crossings = s
                .windows(2)
                .filter(|w| w[0].signum() != w[1].signum())
                .count();
            crossings as f64 / s.len() as f64
        }
        let (wrong, correct, hint) = (
            brightness(&synth::WRONG),
            brightness(&synth::CORRECT),
            brightness(&synth::HINT),
        );
        assert!(wrong < correct, "a miss sounds lower than a hit");
        assert!(correct < hint, "a hint is a light, high glint");
        let len = |n: &[synth::Note]| synth::samples(n).len();
        assert!(
            len(&synth::SOLVED) > len(&synth::CORRECT),
            "solving rings longer"
        );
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
