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
    ($name:literal) => {
        &Icon::svg(
            concat!("engine-", $name),
            include_str!(concat!("../../../../assets/engine-icons/", $name, ".svg")),
        )
    };
}
macro_rules! family {
    ($name:ident, $outline:literal, $solid:literal, $duo:literal, $motion:literal, $duo_motion:expr, $solid_motion:expr) => {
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

/// Interior of the home glyph; the outline stays mounted above this ink.
pub static HOME_FILL: &Icon = glyph!("home-fill");

family!(
    HOME,
    "home-outline",
    "home-solid",
    "home-two-tone",
    "home-motion",
    None,
    None
);
family!(
    PLAY,
    "play-outline",
    "play-solid",
    "play-two-tone",
    "play-motion",
    None,
    None
);
family!(
    REVIEW,
    "review-outline",
    "review-solid",
    "review-two-tone",
    "review-motion",
    None,
    None
);
family!(
    PUZZLE,
    "puzzle-outline",
    "puzzle-solid",
    "puzzle-two-tone",
    "puzzle-motion",
    None,
    None
);
family!(
    HISTORY,
    "history-outline",
    "history-solid",
    "history-two-tone",
    "history-motion",
    None,
    None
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::text::{IconKind, TextSystem, icon::icon_coverage};

    #[test]
    fn all_engine_icons_render_and_hover_clips_are_finite() {
        let mut text = TextSystem::default();
        for family in [
            &HOME, &PLAY, &REVIEW, &PUZZLE, &HISTORY, &DAILY, &TARGET, &TROPHY, &SETTINGS,
        ] {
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
                    !indefinite && (0.20..=0.40).contains(&duration),
                    "{}: {duration}",
                    icon.name
                );
            }
        }
    }
}
