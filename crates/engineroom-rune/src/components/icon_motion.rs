//! Finite per-glyph hover clips driven by Rune's animated-SVG renderer. No app
//! tick, animation thread, or timers: each glyph keeps its finite replay token
//! until the clip settles. Leaving no longer cuts off the current pose.
use crate::state::State;
use engineroom_ui::icons::engine::{self, Family};
use rune::{Anim, AnimPlayback, Curve, Easing, El, el, icon, row};
use rune_kit::Kit;
use std::time::{Duration, Instant};

const CLIP_WINDOW: Duration = Duration::from_millis(400);
const SELECT_SECONDS: f32 = 0.22;
const ICON_FPS: f32 = 60.0;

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
    const COUNT: usize = Self::StartGoal as usize + 1;
    const NAV_COUNT: usize = Self::Settings as usize + 1;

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

/// Transient presentation state. Replays belong to each glyph, not the current
/// pointer target, so moving across the sidebar cannot interrupt another clip.
#[derive(Clone, Copy)]
struct Replay {
    token: u64,
    started: Instant,
}

#[derive(Default)]
pub(crate) struct HoverMotion {
    active: Option<Spot>,
    epoch: u64,
    replays: [Option<Replay>; Spot::COUNT],
}

impl HoverMotion {
    fn hovered(&self, spot: Spot) -> bool {
        self.active == Some(spot)
    }

    fn set_at(&mut self, spot: Spot, inside: bool, enabled: bool, now: Instant) {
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
        let slot = &mut self.replays[spot as usize];
        if !enabled {
            *slot = None;
            return;
        }
        // Brief pointer jitter must not rewind an in-flight clip back to zero.
        if slot.is_some_and(|replay| now.saturating_duration_since(replay.started) < CLIP_WINDOW) {
            return;
        }
        self.epoch = self.epoch.wrapping_add(1);
        *slot = Some(Replay {
            token: self.epoch,
            started: now,
        });
    }

    pub(crate) fn clear(&mut self) {
        self.active = None;
        self.replays.fill(None);
    }

    /// The navigation rows survive page changes, but the page cards unmount.
    /// Preserve navigation clips and forget the cards' replay tokens.
    pub(crate) fn leave_page(&mut self) {
        self.replays[Spot::NAV_COUNT..].fill(None);
        if self
            .active
            .is_some_and(|spot| spot as usize >= Spot::NAV_COUNT)
        {
            self.active = None;
        }
    }

    fn playback(&self, spot: Spot, enabled: bool) -> AnimPlayback {
        if enabled && let Some(replay) = self.replays[spot as usize] {
            AnimPlayback::play().once().restart(replay.token)
        } else {
            AnimPlayback::progress(0.0)
        }
    }
}

pub(crate) fn bind(e: El, spot: Spot) -> El {
    e.on_hover_change(move |s: &mut State, inside, _| {
        s.icon_hover
            .set_at(spot, inside, !s.preferences.reduced_motion, Instant::now());
    })
}

pub(crate) fn feedback(e: El, spot: Spot) -> El {
    // Keep the hitbox and label still. The semantic glyph is the motion, not
    // a second scale animation on the whole navigation row.
    let hover = Curve::tween(0.15, Easing::EASE_IN_OUT);
    bind(e, spot).hover_motion(hover, hover)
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
        Curve::tween(SELECT_SECONDS, Easing::EASE_IN_OUT).into()
    } else {
        Anim::INSTANT
    };
    // Keep the SVG source mounted even when idle or when selection changes.
    // Playing a finite clip to its endpoint prevents the jump on hover exit.
    let playback = s.icon_hover.playback(spot, animated);
    let outline_layer = icon(family.motion, size)
        .color(color)
        .motion(k.motion.control)
        .icon_playback(playback)
        .icon_anim_fps(ICON_FPS)
        .opacity(if selected && spot != Spot::Home {
            0.
        } else {
            1.
        })
        .opacity_motion(fade)
        .key("engine-outline")
        .inert()
        .a11y_hidden();

    if spot == Spot::Home {
        // The house is a single stable contour. Add only its interior ink,
        // rather than crossfading a second silhouette through the first.
        return el()
            .key("engine-glyph")
            .size(size, size)
            .child(
                icon(engine::HOME_FILL, size)
                    .color(color)
                    .motion(k.motion.control)
                    .opacity(if selected { 1. } else { 0. })
                    .opacity_motion(fade)
                    .key("engine-fill")
                    .absolute(0., 0.)
                    .inert()
                    .a11y_hidden(),
            )
            .child(outline_layer)
            .inert()
            .a11y_hidden();
    }

    let solid = family.solid_motion.unwrap_or(family.solid);
    let solid_layer = icon(solid, size)
        .color(color)
        .motion(k.motion.control)
        .icon_playback(playback)
        .icon_anim_fps(ICON_FPS)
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
    let source = family.two_tone_motion.unwrap_or(family.two_tone);
    let glyph = icon(source, k.text_size(18.))
        .color(k.c.icon_base)
        .icon_playback(s.icon_hover.playback(spot, !s.preferences.reduced_motion))
        .icon_anim_fps(ICON_FPS)
        .key("engine-card-glyph")
        .inert()
        .a11y_hidden();
    row().center_y().gap(6.).child(glyph).child(heading)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_leaves_clip_running_and_fast_reentry_does_not_rewind() {
        let mut motion = HoverMotion::default();
        let now = Instant::now();
        assert_eq!(
            motion.playback(Spot::Home, true),
            AnimPlayback::progress(0.)
        );
        motion.set_at(Spot::Home, true, true, now);
        let first = motion.playback(Spot::Home, true);
        assert_ne!(first, AnimPlayback::progress(0.));
        assert_eq!(
            motion.playback(Spot::Home, false),
            AnimPlayback::progress(0.)
        );
        motion.set_at(Spot::Play, true, true, now);
        motion.set_at(Spot::Home, false, true, now);
        assert!(motion.hovered(Spot::Play));
        assert_eq!(motion.playback(Spot::Home, true), first);
        motion.set_at(Spot::Play, false, true, now);
        motion.set_at(Spot::Home, true, true, now + Duration::from_millis(80));
        assert_eq!(motion.playback(Spot::Home, true), first);
        motion.set_at(Spot::Home, false, true, now + CLIP_WINDOW);
        motion.set_at(Spot::Home, true, true, now + CLIP_WINDOW);
        assert_ne!(motion.playback(Spot::Home, true), first);
        motion.clear();
        assert_eq!(
            motion.playback(Spot::Home, true),
            AnimPlayback::progress(0.)
        );
    }

    #[test]
    fn page_change_preserves_nav_motion_but_clears_unmounted_cards() {
        let now = Instant::now();
        let mut motion = HoverMotion::default();
        motion.set_at(Spot::Home, true, true, now);
        let nav = motion.playback(Spot::Home, true);
        motion.set_at(Spot::StartDaily, true, true, now);
        motion.leave_page();
        assert_eq!(motion.playback(Spot::Home, true), nav);
        assert_eq!(
            motion.playback(Spot::StartDaily, true),
            AnimPlayback::progress(0.)
        );
        assert!(!motion.hovered(Spot::StartDaily));
        motion.set_at(Spot::StartDaily, true, false, now + CLIP_WINDOW);
        assert_eq!(
            motion.playback(Spot::StartDaily, true),
            AnimPlayback::progress(0.)
        );
    }

    #[test]
    fn home_selection_adds_ink_without_moving_the_outline() {
        use crate::state::Page;
        use rune::{FrameSnapshot, PaintCommand};

        fn glyph(frame: &FrameSnapshot, id: &str) -> Option<([f32; 4], f32)> {
            frame.commands.iter().find_map(|cmd| match cmd {
                PaintCommand::Icon {
                    name, rect, tint, ..
                } if name == id => Some((*rect, tint.map_or(1., |color| color.a))),
                _ => None,
            })
        }

        let mut rt =
            rune::App::new(crate::spec()).headless_runtime((1220., 900.), rune::Env::new(true, 1.));
        rt.state = State::fixture();
        rt.state.page = Page::Home;
        rt.state.preferences.reduced_motion = false;
        rt.invalidate();
        let before = rt.frame_snapshot(0.).snapshot;
        let outline = glyph(&before, "engine-home-motion").expect("home contour");
        assert!(glyph(&before, "engine-home-fill").is_none_or(|(_, alpha)| alpha < 0.01));

        rt.update(|s, _| s.navigate(Page::Start));
        let _ = rt.frame_snapshot(0.);
        let mid = rt.frame_snapshot(0.08).snapshot;
        let (mid_rect, mid_alpha) = glyph(&mid, "engine-home-fill").expect("animating ink");
        assert_eq!(mid_rect, outline.0);
        assert_eq!(glyph(&mid, "engine-home-motion").unwrap().0, outline.0);
        let end = rt.frame_snapshot(0.4).snapshot;
        let (end_rect, end_alpha) = glyph(&end, "engine-home-fill").expect("selected ink");
        assert_eq!(end_rect, outline.0);
        assert!(
            mid_alpha > 0. && mid_alpha < end_alpha,
            "{mid_alpha} -> {end_alpha}"
        );

        rt.update(|s, _| {
            s.preferences.reduced_motion = true;
            s.navigate(Page::Home);
        });
        let reduced = rt.frame_snapshot(0.).snapshot;
        assert!(glyph(&reduced, "engine-home-fill").is_none_or(|(_, alpha)| alpha < 0.01));
    }

    #[test]
    fn sidebar_hover_targets_remain_stable_without_retriggering_on_stationary_pointer() {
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
        assert!(
            rt.state
                .icon_hover
                .playback(Spot::Puzzle, true)
                .is_playing()
        );
    }
}
