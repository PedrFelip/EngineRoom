//! Original EngineRoom glyph family. Each hover SVG is a finite SMIL clip;
//! consumers must explicitly control playback to prevent mount/idle animation.
use rune::Icon;

pub struct Family {
    pub outline: &'static Icon,
    pub solid: &'static Icon,
    pub two_tone: &'static Icon,
    pub motion: &'static Icon,
    pub two_tone_motion: Option<&'static Icon>,
    pub solid_motion: Option<&'static Icon>,
}

macro_rules! glyph {
    ($name:expr) => {
        &Icon::svg(
            concat!("engine-", $name),
            include_str!(concat!("../../../../assets/engine-icons/", $name, ".svg")),
        )
    };
}
macro_rules! family {
    ($name:ident, $outline:expr, $solid:expr, $duo:expr, $motion:expr, $duo_motion:expr, $solid_motion:expr) => {
        pub static $name: Family = Family {
            outline: glyph!($outline),
            solid: glyph!($solid),
            two_tone: glyph!($duo),
            motion: glyph!($motion),
            two_tone_motion: $duo_motion,
            solid_motion: $solid_motion,
        };
    };
}

/// A glyph used only by navigation rows, which never draw the two-tone layer.
macro_rules! nav_family {
    ($name:ident, $base:literal) => {
        family!(
            $name,
            concat!($base, "-outline"),
            concat!($base, "-solid"),
            concat!($base, "-outline"),
            concat!($base, "-motion"),
            None,
            Some(glyph!(concat!($base, "-solid-motion")))
        );
    };
}

pub const GESTURE_DURATION: std::time::Duration = std::time::Duration::from_millis(400);

pub static LAUNCH: &Icon = glyph!("launch-motion");

family!(
    HOME,
    "home-outline",
    "home-solid",
    "home-two-tone",
    "home-motion",
    None,
    Some(glyph!("home-solid-motion"))
);
family!(
    PLAY,
    "play-outline",
    "play-solid",
    "play-two-tone",
    "play-motion",
    None,
    Some(glyph!("play-solid-motion"))
);
family!(
    REVIEW,
    "review-outline",
    "review-solid",
    "review-two-tone",
    "review-motion",
    None,
    Some(glyph!("review-solid-motion"))
);
family!(
    PUZZLE,
    "puzzle-outline",
    "puzzle-solid",
    "puzzle-two-tone",
    "puzzle-motion",
    None,
    Some(glyph!("puzzle-solid-motion"))
);
family!(
    HISTORY,
    "history-outline",
    "history-solid",
    "history-two-tone",
    "history-motion",
    None,
    Some(glyph!("history-solid-motion"))
);
family!(
    DAILY,
    "daily-outline",
    "daily-solid",
    "daily-two-tone",
    "daily-motion",
    Some(glyph!("daily-two-tone-motion")),
    None
);
family!(
    TARGET,
    "target-outline",
    "target-solid",
    "target-two-tone",
    "target-motion",
    Some(glyph!("target-two-tone-motion")),
    None
);
family!(
    TROPHY,
    "trophy-outline",
    "trophy-solid",
    "trophy-two-tone",
    "trophy-motion",
    Some(glyph!("trophy-two-tone-motion")),
    None
);
family!(
    SETTINGS,
    "settings-outline",
    "settings-solid",
    "settings-two-tone",
    "settings-motion",
    None,
    Some(glyph!("settings-solid-motion"))
);
nav_family!(PREFERENCES, "preferences");
nav_family!(PROCESSOR, "processor");
nav_family!(KEYBOARD, "keyboard");
nav_family!(DATA, "data");
nav_family!(ABOUT, "about");

#[cfg(test)]
mod tests {
    use super::*;
    use rune::text::{IconKind, TextSystem, icon::icon_coverage};

    static ALL: [&Family; 14] = [
        &HOME,
        &PLAY,
        &REVIEW,
        &PUZZLE,
        &HISTORY,
        &DAILY,
        &TARGET,
        &TROPHY,
        &SETTINGS,
        &PREFERENCES,
        &PROCESSOR,
        &KEYBOARD,
        &DATA,
        &ABOUT,
    ];

    #[test]
    fn gestures_change_pixels_at_sidebar_size() {
        let mut text = TextSystem::default();
        let clips = ALL
            .into_iter()
            .flat_map(|f| {
                [Some(f.motion), f.solid_motion, f.two_tone_motion]
                    .into_iter()
                    .flatten()
            })
            .chain([LAUNCH]);
        for (id, clip) in clips.enumerate() {
            assert_eq!(text.icon_kind(clip), IconKind::AnimatedMono);
            let mut changes = 0;
            for frame in 0..=8 {
                let sample = text
                    .animated_icon_quad(
                        clip,
                        (16, 16.),
                        [0., 0.],
                        rune::text::Facing::Upright,
                        frame as f64 * 0.05,
                        0.,
                        id as u64 + 1,
                    )
                    .expect(clip.name);
                if frame > 0 && sample.changed {
                    changes += 1;
                }
            }
            assert!(changes >= 3, "{}: {changes} changed frames", clip.name);
        }
    }

    #[test]
    fn all_engine_icons_render_and_hover_clips_are_finite() {
        let mut text = TextSystem::default();
        assert_eq!(text.icon_kind(LAUNCH), IconKind::AnimatedMono);
        assert_eq!(
            text.icon_anim_clip_info(LAUNCH),
            Some((f64::from(GESTURE_DURATION.as_secs_f32()), false))
        );
        for family in ALL {
            for icon in [family.outline, family.solid, family.two_tone] {
                assert_eq!(icon.view_box(), Some([0., 0., 24., 24.]), "{}", icon.name);
                assert!(
                    icon_coverage(icon, 16).iter().any(|&alpha| alpha != 0),
                    "{}",
                    icon.name
                );
            }
            for icon in std::iter::once(family.motion)
                .chain(family.two_tone_motion)
                .chain(family.solid_motion)
            {
                assert_eq!(
                    text.icon_kind(icon),
                    IconKind::AnimatedMono,
                    "{}",
                    icon.name
                );
                let (duration, indefinite) =
                    text.icon_anim_clip_info(icon).expect("finite SVG clip");
                assert!(
                    !indefinite && duration as f32 == GESTURE_DURATION.as_secs_f32(),
                    "{}: {duration}",
                    icon.name
                );
            }
        }
    }
}
