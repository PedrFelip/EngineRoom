//! Playback is independent of scoring. Input may finish a pending animation.
use crate::{audio::Sound, review_data::squares};
use shakmaty::{Chess, Move};
use std::collections::VecDeque;

pub struct Step {
    pub position: Chess,
    pub last: Move,
    pub entering: bool,
    pub progress: f32,
    duration: f64,
    cue: Option<Sound>,
}
impl Step {
    pub fn offset(&self, index: usize, flipped: bool) -> Option<(f32, f32)> {
        let (from, to) = squares(self.last);
        let source = if index == to {
            from
        } else if self.last.is_castle() {
            let (rook, dest) = if to % 8 == 6 { (7, 5) } else { (0, 3) };
            if index != to / 8 * 8 + dest {
                return None;
            }
            to / 8 * 8 + rook
        } else {
            return None;
        };
        let t = self.progress;
        let remaining = (1. - t * t * (3. - 2. * t)) * if flipped { -1. } else { 1. };
        Some((
            ((source % 8) as f32 - (index % 8) as f32) * remaining,
            ((source / 8) as f32 - (index / 8) as f32) * remaining,
        ))
    }
}

#[derive(Default)]
pub struct Motion {
    steps: VecDeque<Step>,
    start: Option<f64>,
    /// The step on screen while the person, not the clock, moves through them.
    held: Option<usize>,
    pub cue: Option<Sound>,
}
impl Motion {
    pub fn frame(&self) -> Option<&Step> {
        self.steps.get(self.held.unwrap_or(0))
    }
    /// Stops the clock at the first step, already landed: the queued moves are
    /// read one at a time, with nothing in motion.
    pub fn hold(&mut self) {
        for step in &mut self.steps {
            step.progress = 1.;
        }
        self.held = (!self.steps.is_empty()).then_some(0);
        self.cue = self.steps.front_mut().and_then(|step| step.cue.take());
    }
    /// Which step is held, from 1, and how many there are.
    pub fn held(&self) -> Option<(usize, usize)> {
        Some((self.held? + 1, self.steps.len()))
    }
    /// Goes to the next or the previous held step. Past the last one it ends.
    pub fn step(&mut self, forward: bool) {
        let Some(at) = self.held else { return };
        if !forward {
            self.held = Some(at.saturating_sub(1));
        } else if at + 1 < self.steps.len() {
            self.held = Some(at + 1);
            self.cue = self.steps[at + 1].cue.take();
        } else {
            self.clear();
        }
    }
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    pub fn push(
        &mut self,
        position: &Chess,
        last: Move,
        entering: bool,
        seconds: f64,
        cue: Option<Sound>,
    ) {
        self.steps.push_back(Step {
            position: position.clone(),
            last,
            entering,
            progress: 0.,
            duration: seconds,
            cue,
        });
    }
    pub fn tick(&mut self, now: f64, visible: bool, reduced: bool) -> bool {
        let active = !self.steps.is_empty();
        if !visible {
            self.clear();
            return active;
        }
        if self.held.is_some() {
            return false;
        }
        if reduced {
            self.cue = self
                .cue
                .or_else(|| self.steps.front().and_then(|step| step.cue));
            self.steps.clear();
            self.start = None;
            return active;
        }
        if let Some(step) = self.steps.front_mut() {
            let elapsed = now - *self.start.get_or_insert(now);
            if elapsed >= step.duration {
                self.steps.pop_front();
                self.start = (!self.steps.is_empty()).then_some(now);
            } else {
                step.progress = (elapsed / step.duration.min(0.19)).clamp(0., 1.) as f32;
            }
        }
        if let Some(step) = self.steps.front_mut()
            && let Some(cue) = step.cue.take()
        {
            self.cue = Some(cue)
        }
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{Position, uci::UciMove};
    #[test]
    fn held_steps_wait_for_the_person_and_end_after_the_last() {
        let mut p = Chess::default();
        let mut motion = Motion::default();
        for text in ["e2e4", "e7e5"] {
            let m = text.parse::<UciMove>().unwrap().to_move(&p).unwrap();
            p.play_unchecked(m);
            motion.push(&p, m, false, 0.2, Some(Sound::Move));
        }
        motion.hold();
        assert_eq!(motion.held(), Some((1, 2)));
        assert_eq!(motion.cue.take(), Some(Sound::Move));
        for now in [1., 5., 9.] {
            assert!(!motion.tick(now, true, true), "it never asks for a frame");
        }
        let step = motion.frame().unwrap();
        assert_eq!(step.offset(36, false), Some((0., 0.)), "already landed");
        motion.step(true);
        assert_eq!(motion.held(), Some((2, 2)));
        assert_eq!(motion.frame().unwrap().position, p);
        motion.step(false);
        motion.step(false);
        assert_eq!(motion.held(), Some((1, 2)));
        motion.step(true);
        motion.step(true);
        assert!(motion.held().is_none() && motion.frame().is_none());
    }

    #[test]
    fn motion_tracks_orientation_and_reduced_motion_keeps_cue() {
        let mut p = Chess::default();
        let m = "e2e4".parse::<UciMove>().unwrap().to_move(&p).unwrap();
        p.play_unchecked(m);
        let mut motion = Motion::default();
        motion.push(&p, m, true, 0.2, Some(Sound::Move));
        let step = motion.frame().unwrap();
        assert_eq!(step.offset(36, false), Some((0., 2.)));
        assert_eq!(step.offset(36, true), Some((0., -2.)));
        motion.tick(1., true, true);
        assert!(motion.frame().is_none());
        assert_eq!(motion.cue, Some(Sound::Move));
    }
}
