//! Reusable, application-state-generic Rune controls and layout primitives.

use rune::{
    Color, Drag, El, Icon, LoopSpec, Phase, ScrollSpec, TextStyle, col, el, icon, row, text,
};
use rune_kit::{
    Button, ButtonVariant, Callout, ControlSize, IconButton, IconButtonVariant, Kit, Switch,
};

/// Standard vertical rhythm between page-level blocks.
pub const PAGE_GAP: f32 = 24.0;

/// Height of the bar that names every screen.
pub const BAR_HEIGHT: f32 = 44.0;

/// Reading column of pages that hold one short list or form.
pub const COLUMN: f32 = 720.0;

/// Column of pages that put a form beside a board.
pub const WIDE_COLUMN: f32 = 860.0;

/// Width of the pages made of panels.
pub const PANEL_WIDTH: f32 = 1120.0;

/// Space between two panels.
pub const PANEL_GAP: f32 = 16.0;

/// Inner margin of a [`card`].
pub const CARD_PADDING: f32 = 20.0;

/// Height of one line of a list.
pub const ROW_HEIGHT: f32 = 40.0;

/// Viewports of rows a virtual list builds beyond each edge, and how close the
/// view gets to that margin before it moves. Rune's default of two viewports
/// builds five screens of rows on every commit to show one.
pub const LIST_OVERSCAN: (f32, f32) = (0.5, 0.25);

/// Size of the muted subtitle rendered under a page heading.
pub const SUBTITLE_SIZE: f32 = 13.0;

/// Creates a label with a minimum readable font size.
pub fn label(value: impl Into<String>, size: f32, color: Color) -> El {
    text(value)
        .font(TextStyle::new(size.max(12.0), 400.0))
        .color(color)
}

/// Secondary text that explains what is beside it, on as many lines as it needs.
pub fn note(value: impl Into<String>, kit: &Kit) -> El {
    label(value, SUBTITLE_SIZE, kit.c.text_muted)
        .wrap()
        .w_full()
}

/// Creates a page heading using the supplied theme.
pub fn heading(value: &str, kit: &Kit) -> El {
    text(value)
        .font(TextStyle::new(24.0, 600.0))
        .color(kit.c.text_base)
        .wrap()
        .min_w(0.0)
}

/// Creates a one-point line between unrelated groups of one surface.
pub fn rule(kit: &Kit) -> El {
    el().h(1.0).w_full().fill(kit.c.border_muted).a11y_hidden()
}

/// Builds any button with the shared press finish and a stable element key.
/// Screens configure the [`Button`]; how it feels is decided only here.
pub fn action(key: &str, button: Button, kit: &Kit) -> El {
    super::motion::action_feedback(button.build(kit).key(key))
}

/// Typing and clearing both notify the owner, keeping filtered selections valid.
pub fn search_field<S: 'static>(
    edit: &rune::TextEdit,
    label: &str,
    placeholder: &str,
    editor: fn(&mut S) -> &mut rune::TextEdit,
    changed: fn(&mut S),
) -> rune_kit::TextInput {
    let input = rune_kit::TextInput::new(edit)
        .label(label)
        .placeholder(placeholder)
        .height(32.)
        .width(None)
        .leading_icon(&super::icons::SEARCH)
        .leading_icon_size(super::icon_size::INLINE)
        .on_edit(editor)
        .on_change(move |s: &mut S, _| changed(s));
    if edit.text.is_empty() {
        return input;
    }
    input
        .clear_button()
        .clear_button_label("Limpar busca")
        .on_action(move |s: &mut S, _| {
            editor(s).replace_text("");
            changed(s);
        })
}

/// Creates a prominent button with a stable element key.
pub fn button(key: &str, title: &str, kit: &Kit) -> El {
    action(
        key,
        Button::new(title).control_size(ControlSize::ExtraLarge),
        kit,
    )
}

/// Creates a prominent icon button with a stable element key.
pub fn button_icon(key: &str, title: &str, icon: &'static Icon, kit: &Kit) -> El {
    action(
        key,
        Button::new(title)
            .icon(icon)
            .control_size(ControlSize::ExtraLarge),
        kit,
    )
}

/// Creates a button whose label includes a right chevron.
pub fn button_trailing(key: &str, title: &str, variant: ButtonVariant, kit: &Kit) -> El {
    button_trailing_icon(
        key,
        title,
        variant,
        kit,
        &super::icons::RIGHT,
        rune::AnimPlayback::progress(0.),
    )
}

/// Keep the label stationary while playing a trailing glyph.
pub fn button_trailing_icon(
    key: &str,
    title: &str,
    variant: ButtonVariant,
    kit: &Kit,
    glyph: &'static Icon,
    playback: rune::AnimPlayback,
) -> El {
    let label = title.to_owned();
    action(
        key,
        Button::new(title)
            .variant(variant)
            .control_size(ControlSize::ExtraLarge)
            .label_with(move |font, ink| {
                row()
                    .gap(6.0)
                    .center_y()
                    .child(text(label).font(font).color(ink))
                    .child(
                        icon(glyph, super::icon_size::ACTION)
                            .color(ink)
                            .icon_playback(playback)
                            .icon_anim_fps(60.)
                            .inert()
                            .a11y_hidden(),
                    )
            }),
        kit,
    )
}

/// Wraps content in the standard surface, set apart by its fill.
pub fn group(content: El, kit: &Kit) -> El {
    col()
        .w_full()
        .padding(16.0)
        .radius(super::RADIUS_SURFACE)
        .fill(kit.c.bg_base)
        .child(content)
}

/// A panel of a page: like [`group`], with room for a board or a chart.
pub fn card(content: El, kit: &Kit) -> El {
    group(content, kit).padding(CARD_PADDING)
}

/// Names what a [`card`] is about.
pub fn card_title(title: &str, kit: &Kit) -> El {
    text(title)
        .font(TextStyle::new(15.0, 600.0))
        .color(kit.c.text_base)
        .truncate()
}

/// Two panels of equal height sharing `width` in the proportion `left` : `right`.
pub fn split(width: f32, [left, right]: [(El, f32); 2]) -> El {
    let room = width - PANEL_GAP;
    let share = (room * left.1 / (left.1 + right.1)).floor();
    row()
        .w_full()
        .gap(PANEL_GAP)
        .items_stretch()
        .child(left.0.w(share))
        .child(right.0.w(room - share))
}

/// Padding of a [`list`], which leaves its rows concentric with its corners.
const LIST_PADDING: f32 = super::RADIUS_SURFACE - super::RADIUS_CONTROL;

/// Creates the surface shared by the rows of one list.
pub fn list(kit: &Kit) -> El {
    col()
        .w_full()
        .gap(2.0)
        .padding(LIST_PADDING)
        .radius(super::RADIUS_SURFACE)
        .fill(kit.c.bg_base)
}

/// Shapes one row of a [`list`], filled while it is the chosen one.
pub fn list_row(row: El, selected: bool, kit: &Kit) -> El {
    let row = row.w_full().radius(super::RADIUS_CONTROL);
    if selected {
        row.fill(super::selected(kit))
    } else {
        row
    }
}

/// Creates the muted title that heads a section or a group of panels.
pub fn section_title(title: &str, kit: &Kit) -> El {
    text(title)
        .font(kit.ty.ui_medium)
        .color(kit.c.text_muted)
        .pl(4.0)
}

/// Creates a titled section with the standard content surface.
pub fn section(title: &str, content: El, kit: &Kit) -> El {
    col()
        .gap(10.0)
        .w_full()
        .child(section_title(title, kit))
        .child(group(content, kit))
}

/// Creates the bar that names a screen, with its actions at the right edge.
pub fn bar(title: &str, actions: Option<El>, kit: &Kit) -> El {
    bar_with(
        text(title)
            .font(kit.ty.ui_medium)
            .color(kit.c.text_base)
            .truncate()
            .min_w(0.0)
            .key("bar-title"),
        actions,
    )
}

/// [`bar`] with any element in place of the title.
pub fn bar_with(title: El, actions: Option<El>) -> El {
    row()
        .key("page-bar")
        .w_full()
        .h(BAR_HEIGHT)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .child(
            row()
                .key("bar-lead")
                .grow(1.0)
                .min_w(0.0)
                .center_y()
                .child(title),
        )
        .children(actions)
}

/// Stacks a [`bar`] over the scrolling content of its screen.
pub fn screen(bar: El, body: El) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(bar)
        .child(body.key("screen-body"))
}

/// Creates a list whose rows sit straight on the page, with no surface of its own.
pub fn rows() -> El {
    col().w_full().gap(2.0)
}

/// Shapes one line of [`rows`].
pub fn line(row: El, selected: bool, kit: &Kit) -> El {
    list_row(row.min_h(ROW_HEIGHT).px(10.0), selected, kit)
}

/// Creates the standard form footer: secondary action left, primary action right.
/// Without a secondary action the primary keeps the right edge.
pub fn page_actions(back: Option<El>, primary: El) -> El {
    match back {
        Some(back) => row()
            .w_full()
            .flex_wrap()
            .gap(12.0)
            .justify_between()
            .center_y()
            .child(back)
            .child(primary),
        None => row()
            .w_full()
            .flex_wrap()
            .gap(12.0)
            .justify_end()
            .center_y()
            .child(primary),
    }
}

/// Creates the prominent forward action of a screen (contrast surface, trailing chevron).
pub fn primary_button(key: &str, title: &str, kit: &Kit) -> El {
    button_trailing(key, title, ButtonVariant::Submit, kit)
}

/// Creates a secondary ExtraLarge button (back, close, cancel, load more).
pub fn secondary_button(key: &str, title: &str, kit: &Kit) -> El {
    button(key, title, kit)
}

/// Creates a destructive-confirmation ExtraLarge button.
pub fn danger_button(key: &str, title: &str, kit: &Kit) -> El {
    action(
        key,
        Button::new(title)
            .variant(ButtonVariant::Danger)
            .control_size(ControlSize::ExtraLarge),
        kit,
    )
}

/// Creates a quiet ghost button for housekeeping actions beside a primary row.
pub fn ghost_button(key: &str, title: &str, size: ControlSize, kit: &Kit) -> El {
    action(
        key,
        Button::new(title)
            .variant(ButtonVariant::Ghost)
            .control_size(size),
        kit,
    )
}

/// Creates a compact navigation chip (jump moments, filters inside dense panels).
pub fn chip_button(key: &str, title: &str, kit: &Kit) -> El {
    action(
        key,
        Button::new(title).control_size(ControlSize::Large),
        kit,
    )
}

/// Creates the standard small switch with a hidden label (the row carries the visible text).
pub fn switch<S: 'static>(
    key: &str,
    title: &str,
    value: bool,
    change: fn(&mut S),
    kit: &Kit,
) -> El {
    Switch::new(value)
        .control_size(ControlSize::Small)
        .label(title)
        .hide_label()
        .on_toggle(change)
        .build(kit)
        .key(key)
}

/// Creates an empty state with a title, optional description, and optional action.
pub fn empty_state(
    title: &str,
    description: Option<&str>,
    action: Option<El>,
    leading_icon: Option<&'static Icon>,
    kit: &Kit,
) -> El {
    let mut content = col()
        .gap(10.0)
        .child(label(title, 14.0, kit.c.text_base).wrap().w_full());
    if let Some(description) = description {
        content = content.child(
            label(description, SUBTITLE_SIZE, kit.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    if let Some(action) = action {
        content = content.child(action);
    }
    match leading_icon {
        Some(glyph) => group(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(icon(glyph, 20.0).color(kit.c.text_faint))
                .child(content.grow(1.0).min_w(0.0)),
            kit,
        ),
        None => group(content, kit),
    }
}

/// How a [`notice`] went, which picks its colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Success,
    Warning,
    Danger,
}

impl Tone {
    /// Color of the mark that carries the tone.
    pub fn ink(self, kit: &Kit) -> Color {
        match self {
            Self::Neutral => kit.c.text_base,
            Self::Success => kit.c.success.fg,
            Self::Warning => kit.c.warning.fg,
            Self::Danger => kit.c.danger.fg,
        }
    }

    fn fill(self, kit: &Kit) -> Color {
        match self {
            Self::Neutral => kit.c.layer_01,
            _ => self.ink(kit).alpha(0.13),
        }
    }
}

/// Least height of a [`notice`], so one line and two take the same room.
const NOTICE_HEIGHT: f32 = 52.0;

/// One thing the person must read now: a mark, what happened and what it means.
/// Its height holds while one message gives way to another.
pub fn notice(tone: Tone, mark: El, title: El, detail: Option<El>, kit: &Kit) -> El {
    super::motion::arriving(
        row()
            .w_full()
            .min_h(NOTICE_HEIGHT)
            .center_y()
            .gap(10.0)
            .px(12.0)
            .py(6.0)
            .radius(super::RADIUS_CONTROL)
            .fill(tone.fill(kit))
            .child(mark)
            .child(
                col()
                    .grow(1.0)
                    .w(0.0)
                    .gap(2.0)
                    .child(title)
                    .children(detail),
            ),
    )
}

/// What a [`notice`] says first. In plain ink: a tone over its own tint falls
/// under the contrast text needs, so only the mark and the fill carry it.
pub fn notice_title(title: &str, kit: &Kit) -> El {
    text(title)
        .font(TextStyle::new(14.0, 600.0))
        .color(kit.c.text_base)
        .wrap()
        .w_full()
}

/// Actions held at the bottom edge of a screen or of its scrolling column.
pub fn foot(kit: &Kit) -> El {
    col().w_full().gap(8.0).py(8.0).fill(kit.c.page)
}

/// Stands for rows still being read, with their height, so the list lands in
/// its place. A quick answer comes before it shows.
pub fn loading_rows(count: usize, height: f32, kit: &Kit) -> El {
    const WIDTHS: [f32; 4] = [0.46, 0.34, 0.52, 0.4];
    let bar = |width: f32| el().w(width).h(10.0).radius(5.0).fill(kit.c.layer_03);
    rows()
        .key("loading-rows")
        .a11y_hidden()
        .children((0..count).map(|index| {
            let width = WIDTHS[index % WIDTHS.len()];
            row()
                .key(format!("loading-row-{index}"))
                .h(height)
                .px(10.0)
                .gap(12.0)
                .center_y()
                .opacity(1.0 - index as f32 / count as f32)
                .child(bar(0.0).grow(width))
                .child(el().grow(1.0 - width))
                .child(bar(56.0))
        }))
        .looping(LoopSpec::opacity(1.8, 0.0, 0.55, 1.0))
        .enter_delay(0.15)
}

/// What failed and, when trying again can help, the button that does it.
pub fn failure(message: &str, retry: Option<El>, kit: &Kit) -> El {
    col()
        .w_full()
        .gap(10.0)
        .items_start()
        .child(error_callout(message, kit).w_full())
        .children(retry)
}

/// A number under its name.
pub fn metric(name: &str, value: impl Into<String>, color: Color, kit: &Kit) -> El {
    col()
        .gap(4.0)
        .min_w(0.0)
        .child(label(name, SUBTITLE_SIZE, kit.c.text_muted).truncate())
        .child(mono(value, 20.0, color))
}

/// The groove that holds the [`step_button`]s of one sequence and its counter.
pub fn stepper(key: &str, name: &str, kit: &Kit) -> El {
    row()
        .key(key)
        .role("group")
        .label(name)
        .padding(1.0)
        .center_y()
        .radius(kit.radius.md)
        .fill(super::well(kit))
}

/// One step of a [`stepper`].
pub fn step_button(
    key: &str,
    name: &str,
    shortcut: Option<&'static str>,
    glyph: &'static Icon,
    disabled: bool,
    kit: &Kit,
) -> El {
    let mut button = IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .label(name)
        .help(name)
        .disabled(disabled);
    if let Some(shortcut) = shortcut {
        button = button.shortcut(shortcut);
    }
    super::motion::icon_feedback(button.build(kit), kit)
        .key(key)
        .size(32.0, 32.0)
}

/// Creates a danger callout for a page-level error message.
pub fn error_callout(message: &str, kit: &Kit) -> El {
    Callout::danger()
        .description(message)
        .role("alert")
        .build(kit)
}

/// Creates a warning callout for a non-fatal problem the user should notice.
pub fn warning_callout(message: &str, kit: &Kit) -> El {
    Callout::warning()
        .description(message)
        .role("status")
        .build(kit)
}

/// Creates a success callout confirming a completed action.
pub fn success_callout(message: &str, kit: &Kit) -> El {
    Callout::success()
        .description(message)
        .role("status")
        .build(kit)
}

/// Creates a responsive preference row with a title, description, and control.
pub fn setting(title: &str, description: impl Into<String>, control: El, kit: &Kit) -> El {
    row()
        .w_full()
        .flex_wrap()
        .min_h(48.0)
        .py(4.0)
        .center_y()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(200.0)
                .gap(3.0)
                .child(
                    text(title)
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base)
                        .wrap()
                        .w_full(),
                )
                .child(label(description, 12.0, kit.c.text_muted).wrap().w_full()),
        )
        .child(control)
}

/// Settings of one group, set apart by hairlines.
pub fn setting_list(items: impl IntoIterator<Item = El>, k: &Kit) -> El {
    let mut list = col().w_full().gap(10.0);
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            list = list.child(rule(k));
        }
        list = list.child(item);
    }
    list
}

/// Creates an accessible normalized slider using caller-provided state accessors.
pub fn slider<S: 'static>(
    key: &str,
    title: &str,
    value: f32,
    access: fn(&S) -> f32,
    change: fn(&mut S, f32),
    kit: &Kit,
) -> El {
    sized_slider(key, title, value, access, change, 180.0, kit)
}

/// Creates an accessible slider whose drawing and drag geometry share the given width.
pub fn sized_slider<S: 'static>(
    key: &str,
    title: &str,
    value: f32,
    access: fn(&S) -> f32,
    change: fn(&mut S, f32),
    width: f32,
    kit: &Kit,
) -> El {
    const KNOB: f32 = 16.0;
    let travel = width - KNOB;
    el().key(key)
        .role("slider")
        .label(title)
        .focusable(true)
        .range_value(f64::from(value), 0.0, 1.0)
        .range_step(0.05)
        .a11y_value(format!("{:.0}%", value * 100.0))
        .size(width, 28.0)
        .on_step(move |state: &mut S, steps, _| {
            change(state, (access(state) + steps as f32 * 0.05).clamp(0.0, 1.0))
        })
        .on_drag(move |state: &mut S, drag: &mut Drag, tx| {
            let to_value = |x: f32| ((x - KNOB / 2.0) / travel).clamp(0.0, 1.0);
            match drag.phase {
                Phase::Down => {
                    drag.data = access(state);
                    change(state, to_value(drag.x));
                }
                Phase::Move => {
                    change(state, to_value(drag.x));
                    tx.instant();
                }
                Phase::Up if drag.cancelled() => change(state, drag.data),
                Phase::Up => {}
            }
        })
        .child(
            el().size(width, 4.0)
                .radius(2.0)
                .absolute(0.0, 12.0)
                .fill(kit.c.layer_03)
                .a11y_hidden(),
        )
        .child(
            el().size(KNOB / 2.0 + value * travel, 4.0)
                .radius(2.0)
                .absolute(0.0, 12.0)
                .fill(kit.c.bg_accent)
                .a11y_hidden(),
        )
        .child(
            el().key("knob")
                .size(KNOB, KNOB)
                .radius(KNOB / 2.0)
                .absolute(value * travel, 6.0)
                .fill(kit.c.text_base)
                .shadow(1.0, 3.0, Color::BLACK.alpha(0.25))
                .a11y_hidden(),
        )
}

/// Creates an accessible integer slider from a normalized state accessor.
pub fn integer_slider<S: 'static>(
    key: &str,
    title: &str,
    value: usize,
    range: (usize, usize, &str),
    access: fn(&S) -> f32,
    change: fn(&mut S, f32),
    kit: &Kit,
) -> El {
    let (min, max, unit) = range;
    let span = (max - min) as f32;
    let value = value.clamp(min, max);
    let normalized = (value - min) as f32 / span;
    slider::<S>(key, title, normalized, access, change, kit)
        .range_value(value as f64, min as f64, max as f64)
        .range_step(1.0)
        .a11y_value(format!("{value} {unit}"))
        .on_step(move |state: &mut S, steps, _| {
            change(state, (access(state) + steps as f32 / span).clamp(0.0, 1.0))
        })
        .on_step_limit(move |state: &mut S, max, _| change(state, if max { 1.0 } else { 0.0 }))
}

/// Creates a bounded, scrollable page body with caller-selected spacing.
///
/// `key` names the page's content root so that navigating between pages,
/// which all share this scroll container, never reuses one page's unkeyed
/// children for another's.
pub fn page(key: &str, content: El, padding: f32, max_width: f32) -> El {
    col()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .key("page-content")
                .w_full()
                .padding(padding)
                .items_center()
                .child(content.key(key).w_full().max_w(max_width)),
        )
}

/// Creates monospaced text with a minimum readable font size.
pub fn mono(value: impl Into<String>, size: f32, color: Color) -> El {
    text(value)
        .font(TextStyle::new(size.max(12.0), 400.0).mono())
        .color(color)
}
