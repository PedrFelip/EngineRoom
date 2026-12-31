//! Feedback for pressable surfaces and inline disclosures.
use rune::{Curve, Easing, El, Transition};

/// Paint-only feedback. Rune respects the user's reduced motion preference.
fn pressed(element: El, scale: f32) -> El {
    element.press_scale(scale).press_motion(
        Curve::tween(0.08, Easing::ENTER),
        Curve::tween(0.16, Easing::ENTER),
    )
}

pub(crate) fn action_feedback(element: El) -> El {
    pressed(element, 0.97)
}

/// Larger surfaces travel less to keep text legible during a press.
pub fn card_feedback(element: El) -> El {
    pressed(element, 0.99)
}

/// Opens content under the control that asked for it: a short drop from its
/// side, and a quicker way back. Reduced motion keeps only the fade.
pub fn disclosed(e: El) -> El {
    e.transition(Transition::offset(0., -8.).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.2, Easing::ENTER),
            Curve::tween(0.12, Easing::ENTER),
        )
}

/// Something that just happened settles in place from slightly below. What it
/// replaces fades at once, so two messages never read together.
pub(crate) fn arriving(e: El) -> El {
    e.transition(Transition::offset(0., 6.).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.22, Easing::ENTER),
            Curve::tween(0.08, Easing::ENTER),
        )
}

/// Adds consistent tactile feedback without changing an icon button's hit area.
pub fn icon_feedback(button: rune::El, k: &rune_kit::Kit) -> rune::El {
    button
        .press_scale(0.92)
        .motion(k.motion.control)
        .hover_motion(k.motion.control, k.motion.control)
}
