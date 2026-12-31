//! Finite per-glyph hover clips driven by Rune's animated-SVG renderer. No app
//! tick, animation thread, or timers: a hover enter bumps the replay token;
//! leaving or reduced motion holds the exact resting frame.
use crate::state::State;
use engineroom_ui::icons::engine::{self, Family};
use rune::{Anim, AnimPlayback, Curve, Easing, El, el, icon, row};
use rune_kit::Kit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Home,
    Play,
    Review,
    Puzzle,
    History,
    Settings,
    Daily,
    Goal,
    Records,
    Level,
    StartDaily,
    StartGoal,
}

impl Spot {
    fn family(self) -> &'static Family {
        match self {
            Self::Home => &engine::HOME,
            Self::Play => &engine::PLAY,
            Self::Review => &engine::REVIEW,
            Self::Puzzle => &engine::PUZZLE,
            Self::History => &engine::HISTORY,
            Self::Settings => &engine::SETTINGS,
            Self::Daily | Self::StartDaily => &engine::DAILY,
            Self::Goal | Self::StartGoal => &engine::TARGET,
            Self::Records | Self::Level => &engine::TROPHY,
        }
    }
}

/// Transient presentation state, deliberately excluded from saved preferences
/// and sessions. Only one pointer target can own a clip at a time.
#[derive(Default)]
pub(crate) struct HoverMotion {
    active: Option<Spot>,
    epoch: u64,
}

impl HoverMotion {
    fn hovered(&self, spot: Spot) -> bool {
        self.active == Some(spot)
    }
    pub(crate) fn set(&mut self, spot: Spot, inside: bool) {
        if inside {
            self.active = Some(spot);
            self.epoch = self.epoch.wrapping_add(1);
        } else if self.hovered(spot) {
            self.active = None;
        }
    }
    pub(crate) fn clear(&mut self) {
        self.active = None;
    }
    fn playback(&self, spot: Spot, enabled: bool) -> AnimPlayback {
        if enabled && self.hovered(spot) {
            AnimPlayback::play().once().restart(self.epoch)
        } else {
            AnimPlayback::progress(0.0)
        }
    }
}

pub(crate) fn bind(e: El, spot: Spot) -> El {
    e.on_hover_change(move |s: &mut State, inside, _| {
        s.icon_hover.set(spot, inside);
    })
}

pub(crate) fn feedback(e: El, spot: Spot) -> El {
    let hover = Curve::tween(0.12, Easing::EASE_OUT);
    let press = Curve::tween(0.08, Easing::EASE_OUT);
    bind(e, spot)
        .hover_motion(hover, hover)
        .press_scale(0.96)
        .press_motion(press, press)
}

/// Both layers stay keyed and share a fixed box, so selecting a row crossfades
/// the outline and solid glyph without jumping the label or moving hit targets.
pub(crate) fn nav(s: &State, spot: Spot, selected: bool, size: f32, k: &Kit) -> El {
    let family = spot.family();
    let color = if selected || s.icon_hover.hovered(spot) {
        k.c.icon_base
    } else {
        k.c.icon_muted
    };
    let animated = !s.preferences.reduced_motion;
    let fade: Anim = if animated {
        Curve::tween(0.16, Easing::EASE_IN_OUT).into()
    } else {
        Anim::INSTANT
    };
    let hovered = s.icon_hover.hovered(spot);
    let play_outline = animated && hovered && !selected;
    let play_solid = animated && hovered && selected && family.solid_motion.is_some();
    let outline = if play_outline {
        family.motion
    } else {
        family.outline
    };
    let solid = if play_solid {
        family.solid_motion.unwrap_or(family.solid)
    } else {
        family.solid
    };
    let outline_layer = icon(outline, size)
        .color(color)
        .icon_playback(s.icon_hover.playback(spot, play_outline))
        .icon_anim_fps(30.)
        .opacity(if selected { 0. } else { 1. })
        .opacity_motion(fade)
        .key("engine-outline")
        .inert()
        .a11y_hidden();
    let solid_layer = icon(solid, size)
        .color(color)
        .icon_playback(s.icon_hover.playback(spot, play_solid))
        .icon_anim_fps(30.)
        .opacity(if selected { 1. } else { 0. })
        .opacity_motion(fade)
        .key("engine-solid")
        .absolute(0., 0.)
        .inert()
        .a11y_hidden();
    el().key("engine-glyph")
        .size(size, size)
        .child(outline_layer)
        .child(solid_layer)
        .inert()
        .a11y_hidden()
}

/// Decorative card-heading icon. The surrounding card observes hover; the
/// glyph is not a button and creates no additional focus or accessibility item.
pub(crate) fn card(s: &State, spot: Spot, heading: El, k: &Kit) -> El {
    let family = spot.family();
    let play = !s.preferences.reduced_motion
        && s.icon_hover.hovered(spot)
        && family.two_tone_motion.is_some();
    let source = if play {
        family.two_tone_motion.unwrap_or(family.two_tone)
    } else {
        family.two_tone
    };
    let glyph = icon(source, k.text_size(18.))
        .color(k.c.icon_base)
        .icon_playback(s.icon_hover.playback(spot, play))
        .icon_anim_fps(30.)
        .key("engine-card-glyph")
        .inert()
        .a11y_hidden();
    row().center_y().gap(6.).child(glyph).child(heading)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_reentry_restarts_and_leaving_other_target_does_not_cancel() {
        let mut motion = HoverMotion::default();
        assert_eq!(
            motion.playback(Spot::Home, true),
            AnimPlayback::progress(0.)
        );
        motion.set(Spot::Home, true);
        let first = motion.playback(Spot::Home, true);
        assert_ne!(first, AnimPlayback::progress(0.));
        assert_eq!(
            motion.playback(Spot::Home, false),
            AnimPlayback::progress(0.)
        );
        motion.set(Spot::Play, true);
        motion.set(Spot::Home, false);
        assert!(motion.hovered(Spot::Play));
        motion.set(Spot::Play, false);
        motion.set(Spot::Home, true);
        assert_ne!(motion.playback(Spot::Home, true), first);
        motion.clear();
        assert_eq!(
            motion.playback(Spot::Home, true),
            AnimPlayback::progress(0.)
        );
    }
    #[test]
    fn sidebar_hover_replays_without_retriggering_on_stationary_pointer() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            rune::Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        rt.invalidate();
        rt.frame(0.0);
        let (x, y) = rt.find("puzzles-nav").expect("puzzles navigation");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.icon_hover.hovered(Spot::Puzzle));
        let token = rt.state.icon_hover.epoch;
        for _ in 0..25 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.icon_hover.epoch, token);
        let (x, y) = rt.find("settings-nav").expect("settings navigation");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.icon_hover.hovered(Spot::Settings));
        let (x, y) = rt.find("puzzles-nav").expect("puzzles navigation");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.icon_hover.hovered(Spot::Puzzle));
        assert!(rt.state.icon_hover.epoch > token);
    }
}
