//! Shared EngineRoom theme and reusable Rune UI primitives.

pub mod icons;
mod motion;
mod primitives;
pub use motion::{card_feedback, disclosed, icon_feedback};
mod theme;

pub use icons::size as icon_size;
pub use primitives::{
    BAR_HEIGHT, CARD_PADDING, COLUMN, LIST_OVERSCAN, PAGE_GAP, PANEL_GAP, PANEL_WIDTH, ROW_HEIGHT,
    SUBTITLE_SIZE, Tone, WIDE_COLUMN, action, bar, bar_with, button, button_icon, button_trailing,
    button_trailing_icon, card, card_title, chip_button, danger_button, empty_state, error_callout,
    failure, foot, ghost_button, group, heading, integer_slider, label, line, list, list_row,
    loading_rows, metric, mono, note, notice, notice_title, page, page_actions, primary_button,
    rows, rule, screen, search_field, secondary_button, section, section_title, setting,
    setting_list, sized_slider, slider, split, step_button, stepper, success_callout, switch,
    warning_callout,
};
pub use theme::{
    FAMILIES, FONTS, RADIUS_CONTROL, RADIUS_DETAIL, RADIUS_SURFACE, Theme, field_kit, kit,
    segmented_kit, selected, session_swatch, well,
};
