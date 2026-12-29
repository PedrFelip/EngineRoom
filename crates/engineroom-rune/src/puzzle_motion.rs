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
    pub cue: Option<Sound>,
}
impl Motion {
    pub fn frame(&self) -> Option<&Step> {
        self.steps.front()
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
