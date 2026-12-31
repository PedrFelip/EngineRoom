//! Finite per-glyph hover clips driven by Rune's animated-SVG renderer. No app
//! tick, animation thread, or timers: a hover enter bumps the replay token;
//! leaving releases the highlight while the finite gesture settles.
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
    StartGame,
    StartDaily,
    StartGoal,
    Preferences,
    Analysis,
    Shortcuts,
    Data,
    About,
}

impl Spot {
    fn family(self) -> &'static Family {
        match self {
            Self::Home => &engine::HOME,
            Self::Play | Self::StartGame => &engine::PLAY,
            Self::Review => &engine::REVIEW,
            Self::Puzzle => &engine::PUZZLE,
            Self::History => &engine::HISTORY,
            Self::Settings => &engine::SETTINGS,
            Self::Daily | Self::StartDaily => &engine::DAILY,
            Self::Goal | Self::StartGoal => &engine::TARGET,
            Self::Records | Self::Level => &engine::TROPHY,
            Self::Preferences => &engine::PREFERENCES,
            Self::Analysis => &engine::PROCESSOR,
            Self::Shortcuts => &engine::KEYBOARD,
            Self::Data => &engine::DATA,
            Self::About => &engine::ABOUT,
        }
    }
}

/// Transient presentation state, deliberately excluded from saved preferences
/// and sessions. Each gesture can settle independently of pointer focus.
#[derive(Default)]
pub(crate) struct HoverMotion {
    active: Option<Spot>,
    epoch: u64,
    clips: [Option<(u64, std::time::Instant)>; Spot::About as usize + 1],
}

impl HoverMotion {
    pub(crate) fn hovered(&self, spot: Spot) -> bool {
        self.active == Some(spot)
    }
    pub(crate) fn set(&mut self, spot: Spot, inside: bool) {
        self.set_at(spot, inside, std::time::Instant::now());
    }
    fn set_at(&mut self, spot: Spot, inside: bool, now: std::time::Instant) {
        if !inside {
            if self.hovered(spot) {
                self.active = None;
            }
            return;
        }
        if self.hovered(spot) {
            return;
        }
        self.active = Some(spot);
        let clip = &mut self.clips[spot as usize];
        // A quick round trip should not rewind an unfinished one-shot.
        if let Some((_, start)) = *clip
            && now.duration_since(start) < engine::GESTURE_DURATION
        {
            return;
        }
        self.epoch = self.epoch.wrapping_add(1);
        *clip = Some((self.epoch, now));
    }
    fn started(&self, spot: Spot) -> bool {
        self.clips[spot as usize].is_some()
    }
    pub(crate) fn clear(&mut self) {
        self.active = None;
        self.clips.fill(None);
    }
    pub(crate) fn page_changed(&mut self) {
        // Sidebar spots precede Daily. Drop clips for unmounted page controls.
        self.clips[Spot::Daily as usize..].fill(None);
        if self.active.is_some_and(|spot| !self.started(spot)) {
            self.active = None;
        }
    }
    pub(crate) fn playback(&self, spot: Spot, enabled: bool) -> AnimPlayback {
        if let Some((token, _)) = self.clips[spot as usize].filter(|_| enabled) {
            AnimPlayback::play().once().restart(token)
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

pub(crate) fn feedback(s: &State, e: El, spot: Spot) -> El {
    if s.preferences.reduced_motion {
        return bind(e, spot).press_scale(1.);
    }
    let hover = Curve::tween(0.12, Easing::EASE_OUT);
    let press = Curve::tween(0.08, Easing::EASE_OUT);
    bind(e, spot)
        .hover_motion(hover, hover)
        .press_scale(0.99)
        .press_motion(press, hover)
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
        Curve::tween(0.14, Easing::EASE_OUT).into()
    } else {
        Anim::INSTANT
    };
    let started = s.icon_hover.started(spot);
    let play_outline = animated && started && (!selected || family.solid_motion.is_some());
    let play_solid = animated && started && family.solid_motion.is_some();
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
        .icon_anim_fps(60.)
        .opacity(if selected { 0. } else { 1. })
        .opacity_motion(fade)
        .key("engine-outline")
        .inert()
        .a11y_hidden();
    let solid_layer = icon(solid, size)
        .color(color)
        .icon_playback(s.icon_hover.playback(spot, play_solid))
        .icon_anim_fps(60.)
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
        && s.icon_hover.started(spot)
        && family.two_tone_motion.is_some();
    let source = if play {
        family.two_tone_motion.unwrap_or(family.two_tone)
    } else {
        family.two_tone
    };
    let glyph = icon(source, k.text_size(18.))
        .color(k.c.icon_base)
        .icon_playback(s.icon_hover.playback(spot, play))
        .icon_anim_fps(60.)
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
        let start = std::time::Instant::now();
        motion.set_at(Spot::Home, true, start);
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
        assert_eq!(motion.playback(Spot::Home, true), first);
        for ms in [120, 280] {
            motion.set_at(
                Spot::Home,
                true,
                start + std::time::Duration::from_millis(ms),
            );
            assert_eq!(motion.playback(Spot::Home, true), first);
            motion.set(Spot::Home, false);
        }
        motion.set_at(
            Spot::Home,
            true,
            start + std::time::Duration::from_millis(410),
        );
        assert_ne!(motion.playback(Spot::Home, true), first);
        motion.clear();
        assert_eq!(
            motion.playback(Spot::Home, true),
            AnimPlayback::progress(0.)
        );
    }
    #[test]
    fn selection_preserves_the_clip_but_drops_page_local_hover() {
        let mut motion = HoverMotion::default();
        for spot in [
            Spot::Home,
            Spot::Play,
            Spot::Settings,
            Spot::History,
            Spot::Puzzle,
            Spot::Review,
        ] {
            motion.set(spot, true);
            let before = motion.playback(spot, true);
            motion.page_changed();
            assert_eq!(motion.playback(spot, true), before);
            assert!(spot.family().solid_motion.is_some());
        }
        motion.set(Spot::StartGame, true);
        motion.page_changed();
        assert!(!motion.hovered(Spot::StartGame));
    }

    #[test]
    fn launch_hover_keeps_button_still_and_respects_reduced_motion() {
        for reduced in [false, true] {
            let mut rt = rune::App::new(crate::spec()).headless_runtime(
                (720., 560.),
                rune::Env {
                    system_dark: true,
                    scale: 1.,
                },
            );
            rt.state = State::fixture();
            rt.state.preferences.reduced_motion = reduced;
            rt.state.open_play_setup();
            rt.invalidate();
            for _ in 0..60 {
                rt.frame(1. / 60.);
            }
            let before = rt.presented("play-start").unwrap().0;
            let (x, y) = rt.find("play-start").unwrap();
            rt.pointer_move(x, y);
            for _ in 0..25 {
                rt.frame(1. / 60.);
                assert_eq!(rt.presented("play-start").unwrap().0, before);
            }
            let hover = &rt.state.icon_hover;
            assert!(hover.hovered(Spot::StartGame));
            assert_eq!(
                hover.playback(Spot::StartGame, !reduced) == AnimPlayback::progress(0.),
                reduced
            );
            rt.state.toggle_sidebar();
            assert!(!rt.state.icon_hover.started(Spot::StartGame));
        }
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

    #[test]
    fn settings_categories_play_on_hover_and_keep_the_clip_when_chosen() {
        for reduced in [false, true] {
            let mut rt = rune::App::new(crate::spec()).headless_runtime(
                (1220., 900.),
                rune::Env {
                    system_dark: true,
                    scale: 1.,
                },
            );
            rt.state = State::fixture();
            rt.state.preferences.reduced_motion = reduced;
            rt.state.open_settings();
            rt.invalidate();
            for _ in 0..30 {
                rt.frame(1. / 60.);
            }
            let spots = [
                Spot::Preferences,
                Spot::Analysis,
                Spot::Shortcuts,
                Spot::Data,
                Spot::About,
            ];
            for (i, spot) in spots.into_iter().enumerate() {
                let key = format!("settings-tabs/segment{i}");
                let (x, y) = rt.find(&key).expect("settings category");
                rt.pointer_move(x, y);
                rt.frame(1. / 60.);
                assert!(rt.state.icon_hover.hovered(spot), "{key}");
                let clip = rt.state.icon_hover.playback(spot, !reduced);
                assert_eq!(clip == AnimPlayback::progress(0.), reduced, "{key}");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(1. / 60.);
                assert_eq!(rt.state.icon_hover.playback(spot, !reduced), clip, "{key}");
            }
            assert_eq!(rt.state.section, crate::state::SettingsSection::About);
        }
    }
}
