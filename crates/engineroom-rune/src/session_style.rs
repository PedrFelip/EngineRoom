//! Named folders for sidebar presentation. The workspace retains analysis ownership.
use std::collections::{BTreeMap, BTreeSet};

use rune::{El, PointerPress, el, icon};
use rune_kit::Kit;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    play::PlaySession,
    state::{RenderStatus, State, WorkspaceReview},
    theme,
};

/// Bits of a [`GroupSlot`] reserved for the workspace index.
const INDEX_BITS: u32 = 24;
const INDEX_MASK: u32 = (1 << INDEX_BITS) - 1;
/// Bits above the index reserved for the packed [`RenderStatus`].
const STATUS_MASK: u32 = 0xF;

/// A compact reference to a workspace entry inside a sidebar group.
///
/// The low 24 bits are a checked index into [`State::workspace`]; the next
/// four bits carry the render status computed by the grouping pass. Groups
/// store these values instead of borrowing `WorkspaceReview`, and the status
/// is available to the renderer without reading the analysis fields again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupSlot(u32);

impl GroupSlot {
    /// Packs a workspace index and its render status into one word.
    ///
    /// Returns `None` when the index does not fit the index field, so callers
    /// can guard capacity instead of silently truncating a handle.
    pub(crate) fn new(index: usize, status: RenderStatus) -> Option<Self> {
        let index = u32::try_from(index).ok()?;
        if index > INDEX_MASK {
            return None;
        }
        Some(Self((status.code() << INDEX_BITS) | index))
    }

    /// Returns the checked workspace index encoded in the slot.
    pub fn index(self) -> usize {
        (self.0 & INDEX_MASK) as usize
    }

    /// Returns the render status packed by the grouping pass.
    pub(crate) fn status(self) -> RenderStatus {
        RenderStatus::from_code((self.0 >> INDEX_BITS) & STATUS_MASK)
            .expect("group slot carries a valid render status")
    }

    /// Resolves the slot against a workspace, rejecting indexes that do not
    /// belong to that workspace.
    pub fn get(self, workspace: &[WorkspaceReview]) -> Option<&WorkspaceReview> {
        workspace.get(self.index())
    }
}

/// A harmonised swatch from the app's theme scales. `None` is ordinary (no marker).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SessionColor {
    #[default]
    None,
    Blue,
    Green,
    Amber,
    Red,
    Violet,
}
impl SessionColor {
    /// Stable order used by the folder colour picker.
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Blue,
        Self::Green,
        Self::Amber,
        Self::Red,
        Self::Violet,
    ];

    /// Persistent, locale-independent identifier.
    pub fn slug(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Red => "red",
            Self::Violet => "violet",
        }
    }
    fn from_slug(slug: &str) -> Self {
        match slug.trim().to_lowercase().as_str() {
            "blue" | "azul" => Self::Blue,
            "green" | "verde" => Self::Green,
            "amber" | "ambar" | "âmbar" => Self::Amber,
            "red" | "vermelho" => Self::Red,
            "violet" | "violeta" => Self::Violet,
            _ => Self::None,
        }
    }
    /// Human label for menus and group headers.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Sem cor",
            Self::Blue => "Azul",
            Self::Green => "Verde",
            Self::Amber => "Âmbar",
            Self::Red => "Vermelho",
            Self::Violet => "Violeta",
        }
    }
}
impl Serialize for SessionColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.slug())
    }
}
impl<'de> Deserialize<'de> for SessionColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // An unknown colour must not invalidate the whole preferences document.
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(value.as_str().map_or(Self::None, Self::from_slug))
    }
}

/// A named folder has its own identity; multiple folders may share a colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionFolder {
    pub id: String,
    pub name: String,
    pub color: SessionColor,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredPresentation")]
pub struct SessionPresentation {
    pub folders: Vec<SessionFolder>,
    pub collapsed_folders: BTreeSet<String>,
}

/// Legacy colour labels become named folders exactly once on loading.
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredPresentation {
    folders: Vec<SessionFolder>,
    collapsed_folders: BTreeSet<String>,
    colors: BTreeMap<String, SessionColor>,
    collapsed_groups: BTreeSet<SessionColor>,
}
impl From<StoredPresentation> for SessionPresentation {
    fn from(stored: StoredPresentation) -> Self {
        let mut seen_ids = BTreeSet::new();
        let folders = stored
            .folders
            .into_iter()
            .filter_map(|mut folder| {
                folder.name = folder.name.trim().to_owned();
                let valid_id = !folder.id.is_empty()
                    && !folder.id.contains('/')
                    && seen_ids.insert(folder.id.clone());
                let valid_name = !folder.name.is_empty() && folder.name.chars().count() <= 80;
                (valid_id && valid_name).then_some(folder)
            })
            .collect();
        let mut result = Self {
            folders,
            collapsed_folders: stored.collapsed_folders,
        };
        for color in stored.colors.into_values().collect::<BTreeSet<_>>() {
            if color == SessionColor::None {
                continue;
            }
            let id = format!("legacy-{}", color.slug());
            if seen_ids.insert(id.clone()) {
                result.folders.push(SessionFolder {
                    id: id.clone(),
                    name: color.label().into(),
                    color,
                });
            }
            if stored.collapsed_groups.contains(&color) {
                result.collapsed_folders.insert(id);
            }
        }
        result
            .collapsed_folders
            .retain(|id| seen_ids.contains(id.as_str()));
        result
    }
}

#[derive(Clone, Debug)]
pub struct FolderEditor {
    pub id: Option<String>,
    pub session: Option<SessionKey>,
    pub color: SessionColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderState {
    Open,
    Collapsed,
}

/// Decorative colour swatch; folder names supply the accessible identity.
pub fn marker(color: SessionColor, k: &Kit) -> El {
    el().key(format!("session-swatch-{}", color.slug()))
        .size(14.0, 14.0)
        .center()
        .children((color != SessionColor::None).then(|| {
            el().size(7.0, 7.0)
                .radius(3.5)
                .fill(theme::session_swatch(color.slug(), theme::kit_theme(k)))
                .border(0.5, k.c.border_base)
        }))
        .a11y_hidden()
        .inert()
}

/// Folder silhouette for section headers, including folders without an accent colour.
pub fn folder_marker(color: SessionColor, state: FolderState, k: &Kit) -> El {
    icon(
        match state {
            FolderState::Open => &rune_kit::glyphs::FOLDER_OPEN,
            FolderState::Collapsed => &rune_kit::glyphs::FOLDER,
        },
        16.0,
    )
    .color(if color == SessionColor::None {
        k.c.icon_muted
    } else {
        theme::session_swatch(color.slug(), theme::kit_theme(k))
    })
    .a11y_hidden()
    .inert()
}

/// Identity of a sidebar session, keeping review and game keys in disjoint namespaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionKey {
    Review(u64),
    Play(u64),
}

impl std::fmt::Display for SessionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Review(key) | Self::Play(key) => write!(f, "{key}"),
        }
    }
}

/// A grouped sidebar entry: either a review slot or a game slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionEntry {
    Review(GroupSlot),
    Play(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragItem {
    Session(SessionKey),
    Folder(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertSide {
    Before,
    After,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionDropTarget {
    Folder(String),
    Unfiled,
    Reorder(DragItem, InsertSide),
}

#[derive(Clone, Debug)]
pub struct SessionDrag {
    pub item: DragItem,
    pub point: [f32; 2],
    pub target: Option<SessionDropTarget>,
}

fn relative_position<T: PartialEq>(
    items: impl Iterator<Item = T>,
    source: &T,
    target: &T,
) -> Option<InsertSide> {
    if source == target {
        return None;
    }
    let mut matches = items.filter(|item| item == source || item == target);
    let first = matches.next()?;
    matches.next()?;
    Some(if &first == source {
        InsertSide::After
    } else {
        InsertSide::Before
    })
}

fn move_to<T>(items: &mut Vec<T>, source: impl Fn(&T) -> bool, target: impl Fn(&T) -> bool) {
    if let Some(from) = items.iter().position(source)
        && let Some(to) = items.iter().position(target)
        && from != to
    {
        let item = items.remove(from);
        items.insert(to, item);
    }
}

pub struct SessionGroup<'a> {
    pub folder: Option<&'a SessionFolder>,
    /// Reviews and games, in the order they should be rendered.
    pub entries: Vec<SessionEntry>,
}

fn display_groups<'a>(
    workspace: &'a [WorkspaceReview],
    plays: &'a [PlaySession],
    presentation: &'a SessionPresentation,
    order: &[SessionKey],
) -> Vec<SessionGroup<'a>> {
    // Every entry packs its own status straight from its data, active or not.
    let status_for = |entry: &WorkspaceReview| entry.render_status();
    debug_assert!(workspace.windows(2).all(|pair| pair[0].key < pair[1].key));
    let mut groups: Vec<SessionGroup<'a>> = presentation
        .folders
        .iter()
        .map(|folder| SessionGroup {
            folder: Some(folder),
            entries: Vec::new(),
        })
        .collect();
    let unfiled_group = presentation.folders.len();
    groups.push(SessionGroup {
        folder: None,
        entries: Vec::new(),
    });

    // Flat folder index sorted by id: folder id -> group index. Group order
    // matches folder order, so the index doubles as the group. A binary search
    // over this contiguous array replaces the per-pass HashMap.
    let mut folder_order: Vec<usize> = (0..presentation.folders.len()).collect();
    folder_order.sort_unstable_by_key(|&index| presentation.folders[index].id.as_str());
    let folder_group = |id: &str| -> Option<usize> {
        let position = folder_order
            .binary_search_by(|&index| presentation.folders[index].id.as_str().cmp(id))
            .ok()?;
        Some(folder_order[position])
    };

    let mut placed_reviews = vec![false; workspace.len()];
    let mut placed_plays = vec![false; plays.len()];
    let mut placements: Vec<(usize, SessionEntry)> =
        Vec::with_capacity(workspace.len() + plays.len());

    // The explicit order is global: filtering it by folder membership keeps
    // reviews and games interleaved exactly as the user arranged them.
    for key in order {
        match key {
            SessionKey::Review(key) => {
                let Some(slot) = workspace_slot(workspace, *key) else {
                    continue;
                };
                if placed_reviews[slot] {
                    continue;
                }
                placed_reviews[slot] = true;
                let entry = &workspace[slot];
                let group = entry
                    .folder_id
                    .as_deref()
                    .and_then(folder_group)
                    .unwrap_or(unfiled_group);
                if let Some(handle) = GroupSlot::new(slot, status_for(entry)) {
                    placements.push((group, SessionEntry::Review(handle)));
                }
            }
            SessionKey::Play(key) => {
                let Some(slot) = play_slot(plays, *key) else {
                    continue;
                };
                if placed_plays[slot] {
                    continue;
                }
                placed_plays[slot] = true;
                let entry = &plays[slot];
                let group = entry
                    .folder_id
                    .as_deref()
                    .and_then(folder_group)
                    .unwrap_or(unfiled_group);
                placements.push((group, SessionEntry::Play(slot)));
            }
        }
    }

    // A stale or partial order must never hide a session: append the missing
    // ones in their natural (creation) order.
    for (slot, entry) in workspace.iter().enumerate() {
        if placed_reviews[slot] {
            continue;
        }
        let group = entry
            .folder_id
            .as_deref()
            .and_then(folder_group)
            .unwrap_or(unfiled_group);
        if let Some(handle) = GroupSlot::new(slot, status_for(entry)) {
            placements.push((group, SessionEntry::Review(handle)));
        }
    }
    for (slot, entry) in plays.iter().enumerate() {
        if placed_plays[slot] {
            continue;
        }
        let group = entry
            .folder_id
            .as_deref()
            .and_then(folder_group)
            .unwrap_or(unfiled_group);
        placements.push((group, SessionEntry::Play(slot)));
    }

    for (group, entry) in placements {
        groups[group].entries.push(entry);
    }
    groups
}

fn workspace_slot(workspace: &[WorkspaceReview], key: u64) -> Option<usize> {
    // The workspace appends monotonic keys and retains their order on close.
    workspace.binary_search_by_key(&key, |entry| entry.key).ok()
}

fn workspace_entry(workspace: &[WorkspaceReview], key: u64) -> Option<&WorkspaceReview> {
    Some(&workspace[workspace_slot(workspace, key)?])
}

fn play_slot(plays: &[PlaySession], key: u64) -> Option<usize> {
    // Games are appended in creation order and keep that order on close.
    plays.iter().position(|entry| entry.key == key)
}

impl State {
    pub fn session_groups(&self) -> Vec<SessionGroup<'_>> {
        display_groups(
            &self.workspace.reviews,
            &self.play.sessions,
            &self.preferences.sessions,
            &self.sessions.order,
        )
    }

    /// Rebuilds the global order after a restore, dropping stale keys and
    /// appending sessions a saved order does not mention yet.
    pub(crate) fn normalize_session_order(&mut self) {
        let existing = std::mem::take(self.sessions.order_mut());
        let mut seen = BTreeSet::new();
        for key in existing {
            let exists = match key {
                SessionKey::Review(key) => workspace_slot(&self.workspace.reviews, key).is_some(),
                SessionKey::Play(key) => play_slot(&self.play.sessions, key).is_some(),
            };
            if exists && seen.insert(key) {
                self.sessions.order_mut().push(key);
            }
        }
        for entry in &self.workspace.reviews {
            let key = SessionKey::Review(entry.key);
            if seen.insert(key) {
                self.sessions.order_mut().push(key);
            }
        }
        for entry in &self.play.sessions {
            let key = SessionKey::Play(entry.key);
            if seen.insert(key) {
                self.sessions.order_mut().push(key);
            }
        }
    }

    pub(crate) fn contains_session(&self, key: SessionKey) -> bool {
        match key {
            SessionKey::Review(key) => workspace_entry(&self.workspace.reviews, key).is_some(),
            SessionKey::Play(key) => play_slot(&self.play.sessions, key).is_some(),
        }
    }

    fn session_folder_id(&self, key: SessionKey) -> Option<&str> {
        match key {
            SessionKey::Review(key) => workspace_entry(&self.workspace.reviews, key)?
                .folder_id
                .as_deref(),
            SessionKey::Play(key) => play_slot(&self.play.sessions, key)
                .and_then(|slot| self.play.sessions[slot].folder_id.as_deref()),
        }
    }

    fn order_rank(&self, key: SessionKey) -> (usize, SessionKey) {
        (
            self.sessions
                .order
                .iter()
                .position(|entry| *entry == key)
                .unwrap_or(usize::MAX),
            key,
        )
    }

    pub fn session_drop_target(&self, item: &DragItem, path: &str) -> Option<SessionDropTarget> {
        let segments: Vec<&str> = path.split('/').collect();
        let folder = segments
            .iter()
            .find_map(|key| key.strip_prefix("session-folder-"));
        let target_key = segments.iter().find_map(|key| {
            if let Some(key) = key.strip_prefix("play-session-") {
                key.parse::<u64>().ok().map(SessionKey::Play)
            } else {
                key.strip_prefix("session-")?
                    .parse::<u64>()
                    .ok()
                    .map(SessionKey::Review)
            }
        });
        match item {
            DragItem::Folder(source) => {
                let target = folder?;
                let side = relative_position(
                    self.preferences
                        .sessions
                        .folders
                        .iter()
                        .map(|folder| folder.id.as_str()),
                    &source.as_str(),
                    &target,
                )?;
                Some(SessionDropTarget::Reorder(
                    DragItem::Folder(target.into()),
                    side,
                ))
            }
            DragItem::Session(source) => {
                let current = self.session_folder_id(*source).map(str::to_owned);
                if let Some(folder) = folder
                    && current.as_deref() != Some(folder)
                {
                    return Some(SessionDropTarget::Folder(folder.into()));
                }
                let Some(target) = target_key else {
                    if current.is_some() && segments.contains(&"session-unfiled") {
                        return Some(SessionDropTarget::Unfiled);
                    }
                    return None;
                };
                if target == *source
                    || !self.contains_session(target)
                    || self.session_folder_id(target) != current.as_deref()
                {
                    return None;
                }
                let side = if self.order_rank(*source) < self.order_rank(target) {
                    InsertSide::After
                } else {
                    InsertSide::Before
                };
                Some(SessionDropTarget::Reorder(DragItem::Session(target), side))
            }
        }
    }

    pub fn apply_session_drop(&mut self, item: DragItem, target: SessionDropTarget) {
        match (item, target) {
            (DragItem::Session(key), SessionDropTarget::Folder(id)) => {
                self.move_session(key, Some(id));
            }
            (DragItem::Session(key), SessionDropTarget::Unfiled) => self.move_session(key, None),
            (DragItem::Folder(source), SessionDropTarget::Reorder(DragItem::Folder(target), _)) => {
                self.sessions.presentation_changed();
                move_to(
                    &mut self.preferences.sessions.folders,
                    |folder| folder.id == source,
                    |folder| folder.id == target,
                );
            }
            (
                DragItem::Session(source),
                SessionDropTarget::Reorder(DragItem::Session(target), _),
            ) => {
                if !self.contains_session(source)
                    || !self.contains_session(target)
                    || self.session_folder_id(source) != self.session_folder_id(target)
                {
                    return;
                }
                self.normalize_session_order();
                move_to(
                    self.sessions.order_mut(),
                    |key| *key == source,
                    |key| *key == target,
                );
            }
            _ => {}
        }
    }

    pub fn forget_session_order(&mut self, key: SessionKey) {
        self.sessions.order_mut().retain(|entry| *entry != key);
    }

    pub fn session_folder(&self, key: SessionKey) -> Option<&SessionFolder> {
        let id = self.session_folder_id(key)?;
        self.preferences
            .sessions
            .folders
            .iter()
            .find(|folder| folder.id == id)
    }
    pub fn move_session(&mut self, key: SessionKey, folder: Option<String>) {
        self.sessions.menu = None;
        if folder.as_ref().is_some_and(|id| {
            !self
                .preferences
                .sessions
                .folders
                .iter()
                .any(|folder| &folder.id == id)
        }) {
            return;
        }
        let previous = match key {
            SessionKey::Review(key) => {
                let Some(index) = self
                    .workspace
                    .reviews
                    .iter()
                    .position(|entry| entry.key == key)
                else {
                    return;
                };
                let previous = self.workspace.reviews[index].folder_id.clone();
                self.workspace.reviews[index].folder_id = folder.clone();
                previous
            }
            SessionKey::Play(key) => {
                let Some(index) = self.play.sessions.iter().position(|entry| entry.key == key)
                else {
                    return;
                };
                let previous = self.play.sessions[index].folder_id.clone();
                self.play.sessions[index].folder_id = folder.clone();
                previous
            }
        };
        if previous != folder {
            self.forget_session_order(key);
            self.sessions.order_mut().push(key);
        }
        if let Some(id) = &folder
            && self.preferences.sessions.collapsed_folders.remove(id)
        {
            self.sessions.presentation_changed();
        }
    }
    pub fn edit_folder(&mut self, id: Option<String>, session: Option<SessionKey>) {
        self.sessions.menu = None;
        self.sessions.folder_menu = None;
        let folder = id.as_ref().and_then(|id| {
            self.preferences
                .sessions
                .folders
                .iter()
                .find(|folder| &folder.id == id)
        });
        let color = folder.map_or(SessionColor::Blue, |folder| folder.color);
        let initial_name = folder.map_or(String::new(), |folder| folder.name.clone());
        self.sessions.folder_name.replace_text(&initial_name);
        self.sessions.folder_editor = Some(FolderEditor { id, session, color });
    }
    pub fn save_folder(&mut self) {
        if self.sessions.folder_editor.is_none() {
            return;
        }
        let name = self.sessions.folder_name.text.trim().to_string();
        if name.is_empty() || name.chars().count() > 80 {
            return;
        }
        let editor = self.sessions.folder_editor.take().expect("editor exists");
        let id = if let Some(id) = editor.id {
            let Some(folder) = self
                .preferences
                .sessions
                .folders
                .iter_mut()
                .find(|folder| folder.id == id)
            else {
                return;
            };
            folder.name = name;
            folder.color = editor.color;
            id
        } else {
            let mut number = 1_u64;
            let id = loop {
                let id = format!("folder-{number}");
                if !self
                    .preferences
                    .sessions
                    .folders
                    .iter()
                    .any(|folder| folder.id == id)
                {
                    break id;
                }
                number += 1;
            };
            self.preferences.sessions.folders.push(SessionFolder {
                id: id.clone(),
                name,
                color: editor.color,
            });
            id
        };
        self.sessions.presentation_changed();
        if let Some(key) = editor.session {
            self.move_session(key, Some(id));
        }
    }
    pub fn delete_folder(&mut self, id: &str) {
        self.sessions.folder_menu = None;
        self.sessions.presentation_changed();
        self.preferences
            .sessions
            .folders
            .retain(|folder| folder.id != id);
        for index in 0..self.workspace.reviews.len() {
            if self.workspace.reviews[index].folder_id.as_deref() == Some(id) {
                self.workspace.reviews[index].folder_id = None;
            }
        }
        for index in 0..self.play.sessions.len() {
            if self.play.sessions[index].folder_id.as_deref() == Some(id) {
                self.play.sessions[index].folder_id = None;
            }
        }
        self.preferences.sessions.collapsed_folders.remove(id);
        self.sessions.folder_editor = None;
    }
    pub fn toggle_folder(&mut self, id: String) {
        self.sessions.presentation_changed();
        if !self.preferences.sessions.collapsed_folders.remove(&id) {
            self.preferences.sessions.collapsed_folders.insert(id);
        }
    }
    pub fn open_session_menu(&mut self, key: SessionKey, press: PointerPress) {
        self.sessions.folder_menu = None;
        self.sessions.menu = Some((key, press));
    }
    /// Closes whichever kind of session the sidebar menu targets.
    pub fn close_session(&mut self, key: SessionKey) {
        match key {
            SessionKey::Review(key) => self.close_review(key),
            SessionKey::Play(key) => self.close_play(key),
        }
    }
    pub fn open_folder_menu(&mut self, id: String, press: PointerPress) {
        self.sessions.menu = None;
        self.sessions.folder_menu = Some((id, press));
    }
    pub fn close_session_menu(&mut self) {
        self.sessions.menu = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create(state: &mut State, name: &str, color: SessionColor) -> String {
        state.edit_folder(None, None);
        state.sessions.folder_name.replace_text(name);
        state.sessions.folder_editor.as_mut().unwrap().color = color;
        state.save_folder();
        state
            .preferences
            .sessions
            .folders
            .last()
            .unwrap()
            .id
            .clone()
    }

    fn review_keys(state: &State, entries: &[SessionEntry]) -> Vec<u64> {
        entries
            .iter()
            .filter_map(|slot| match slot {
                SessionEntry::Review(slot) => {
                    slot.get(&state.workspace.reviews).map(|entry| entry.key)
                }
                SessionEntry::Play(_) => None,
            })
            .collect()
    }

    #[test]
    fn legacy_colors_migrate_and_new_documents_roundtrip() {
        let old = r#"{"colors":{"a":"blue","b":"blue","c":"rosa","d":"green"},"collapsed_groups":["blue","unknown"],"group_by_color":true}"#;
        let migrated: SessionPresentation = serde_json::from_str(old).unwrap();
        assert_eq!(migrated.folders.len(), 2);
        assert!(migrated.folders.iter().any(|folder| folder.name == "Azul"));
        assert!(migrated.collapsed_folders.contains("legacy-blue"));
        let json = serde_json::to_string(&migrated).unwrap();
        assert!(!json.contains("collapsed_groups"));
        assert_eq!(
            serde_json::from_str::<SessionPresentation>(&json).unwrap(),
            migrated
        );
        let empty: SessionPresentation = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, SessionPresentation::default());
    }

    #[test]
    fn folders_with_the_same_color_are_independent_and_keep_empty_folders() {
        let mut state = State::fixture();
        let first = create(&mut state, "Aberturas", SessionColor::Blue);
        let second = create(&mut state, "Torneio", SessionColor::Blue);
        assert_ne!(first, second);
        let key = state.workspace.reviews[0].key;
        let original: Vec<_> = state
            .workspace
            .reviews
            .iter()
            .map(|entry| entry.key)
            .collect();
        state.move_session(SessionKey::Review(key), Some(first.clone()));
        state.toggle_folder(second.clone());
        state.move_session(SessionKey::Review(key), Some(second.clone()));
        assert_eq!(
            state.session_folder(SessionKey::Review(key)).unwrap().id,
            second
        );
        assert!(
            !state
                .preferences
                .sessions
                .collapsed_folders
                .contains(&second)
        );
        let groups = state.session_groups();
        assert!(
            groups
                .iter()
                .find(|group| group.folder.is_some_and(|folder| folder.id == first))
                .unwrap()
                .entries
                .is_empty()
        );
        assert_eq!(
            state
                .workspace
                .reviews
                .iter()
                .map(|entry| entry.key)
                .collect::<Vec<_>>(),
            original
        );
        state.move_session(SessionKey::Review(key), None);
        assert!(state.session_folder(SessionKey::Review(key)).is_none());
    }

    #[test]
    fn explicit_order_tracks_moves_and_closes() {
        let mut state = crate::fixtures::workspace_scene();
        let folder = create(&mut state, "Estudos", SessionColor::Blue);
        let first = state.workspace.reviews[0].key;
        let second = state.workspace.reviews[1].key;
        state.move_session(SessionKey::Review(first), Some(folder.clone()));
        state.move_session(SessionKey::Review(second), Some(folder.clone()));
        state.apply_session_drop(
            DragItem::Session(SessionKey::Review(first)),
            SessionDropTarget::Reorder(
                DragItem::Session(SessionKey::Review(second)),
                InsertSide::After,
            ),
        );
        let keys = |state: &State| review_keys(state, &state.session_groups()[0].entries);
        assert_eq!(keys(&state), [second, first]);

        state.move_session(SessionKey::Review(second), None);
        assert_eq!(keys(&state), [first]);
        state.move_session(SessionKey::Review(second), Some(folder));
        assert_eq!(keys(&state), [first, second]);
        state.close_review(first);
        assert_eq!(keys(&state), [second]);
        assert_eq!(state.workspace.reviews[0].key, second);
    }

    #[test]
    fn grouping_keeps_sessions_visible_and_reorderable_when_order_is_incomplete() {
        let mut state = crate::fixtures::workspace_scene();
        let folder = create(&mut state, "Estudos", SessionColor::Blue);
        let first = state.workspace.reviews[0].key;
        let second = state.workspace.reviews[1].key;
        state.move_session(SessionKey::Review(first), Some(folder.clone()));
        state.move_session(SessionKey::Review(second), Some(folder.clone()));
        state.sessions.order = vec![
            SessionKey::Review(second),
            SessionKey::Review(second),
            SessionKey::Review(u64::MAX),
        ];

        let groups = state.session_groups();
        assert_eq!(review_keys(&state, &groups[0].entries), [second, first]);
        assert!(groups[1].entries.is_empty());

        state.apply_session_drop(
            DragItem::Session(SessionKey::Review(second)),
            SessionDropTarget::Reorder(
                DragItem::Session(SessionKey::Review(first)),
                InsertSide::After,
            ),
        );
        assert_eq!(
            review_keys(&state, &state.session_groups()[0].entries),
            [first, second]
        );
    }

    #[test]
    fn editing_and_deleting_folder_preserve_sessions() {
        let mut state = State::fixture();
        let id = create(&mut state, "  Aberturas  ", SessionColor::Blue);
        let key = state.workspace.reviews[0].key;
        state.move_session(SessionKey::Review(key), Some(id.clone()));
        state.edit_folder(Some(id.clone()), None);
        state.sessions.folder_name.replace_text("Estudos");
        state.sessions.folder_editor.as_mut().unwrap().color = SessionColor::Red;
        state.save_folder();
        let folder = state.session_folder(SessionKey::Review(key)).unwrap();
        assert_eq!(folder.name, "Estudos");
        assert_eq!(folder.color, SessionColor::Red);
        state.toggle_folder(id.clone());
        let count = state.workspace.reviews.len();
        state.delete_folder(&id);
        assert!(state.session_folder(SessionKey::Review(key)).is_none());
        assert_eq!(state.workspace.reviews.len(), count);
        assert!(state.preferences.sessions.collapsed_folders.is_empty());
        assert!(
            state
                .workspace
                .reviews
                .iter()
                .all(|entry| entry.folder_id.is_none())
        );
    }

    #[test]
    fn invalid_names_and_unknown_destinations_do_not_change_preferences() {
        let mut state = State::fixture();
        for name in ["   ".to_string(), "a".repeat(81)] {
            state.edit_folder(None, None);
            state.sessions.folder_name.replace_text(&name);
            state.save_folder();
            assert!(state.sessions.folder_editor.is_some());
            assert!(state.preferences.sessions.folders.is_empty());
        }
        state.move_session(
            SessionKey::Review(state.workspace.reviews[0].key),
            Some("missing".into()),
        );
        assert!(
            state
                .workspace
                .reviews
                .iter()
                .all(|entry| entry.folder_id.is_none())
        );
    }

    #[test]
    fn newly_opened_sessions_are_unfiled_even_for_the_same_pgn() {
        let mut state = State::fixture();
        let id = create(&mut state, "Estudos", SessionColor::Violet);
        let first = state.workspace.reviews[0].key;
        let config = state.workspace.reviews[0].config.clone();
        state.move_session(SessionKey::Review(first), Some(id.clone()));
        state.register_review(config.clone());
        let second = state.workspace.active.unwrap();
        assert!(state.session_folder(SessionKey::Review(second)).is_none());
        assert_eq!(
            state.session_folder(SessionKey::Review(first)).unwrap().id,
            id
        );
        state.navigate(crate::state::Page::Home);
        state.activate_review(first);
        state.navigate(crate::state::Page::Home);
        assert_eq!(
            state.session_folder(SessionKey::Review(first)).unwrap().id,
            id
        );
        state.close_review(first);
        state.register_review(config);
        assert!(
            state
                .session_folder(SessionKey::Review(state.workspace.active.unwrap()))
                .is_none()
        );
    }
    #[test]
    fn group_slot_packs_status_and_guards_capacity() {
        for status in [
            RenderStatus::Preview,
            RenderStatus::Running,
            RenderStatus::Complete,
            RenderStatus::Error,
        ] {
            let slot = GroupSlot::new(3, status).expect("slot fits");
            assert_eq!(slot.index(), 3);
            assert_eq!(slot.status(), status);
        }
        assert!(GroupSlot::new(INDEX_MASK as usize, RenderStatus::Preview).is_some());
        assert_eq!(
            GroupSlot::new((1_u32 << INDEX_BITS) as usize, RenderStatus::Preview),
            None,
            "index that does not fit must be rejected"
        );

        let state = State::fixture();
        let in_range = GroupSlot::new(0, RenderStatus::Preview).expect("slot 0");
        assert!(
            in_range
                .get(&state.workspace.reviews)
                .is_some_and(|entry| entry.key == state.workspace.reviews[0].key)
        );
        let out_of_range =
            GroupSlot::new(state.workspace.reviews.len() + 1000, RenderStatus::Preview)
                .expect("index still fits the packed field");
        assert!(out_of_range.get(&state.workspace.reviews).is_none());
    }

    #[test]
    fn stored_presentation_validates_folder_invariants_and_unicode_color_labels() {
        for raw in [r#""Âmbar""#, r#""âmbar""#, r#""ÂMBAR""#, r#""amber""#] {
            assert_eq!(
                serde_json::from_str::<SessionColor>(raw).unwrap(),
                SessionColor::Amber,
                "failed for {raw}"
            );
        }
        let doc = format!(
            r#"{{"folders":[
                {{"id":"valid","name":"  Aberturas  ","color":"Âmbar"}},
                {{"id":"valid","name":"Duplicada","color":"blue"}},
                {{"id":"bad/slash","name":"Com barra","color":"green"}},
                {{"id":"","name":"Sem id","color":"red"}},
                {{"id":"blank","name":"   ","color":"violet"}},
                {{"id":"long","name":"{}","color":"blue"}}
            ],"collapsed_folders":["valid","bad/slash"]}}"#,
            "x".repeat(81)
        );
        let loaded: SessionPresentation = serde_json::from_str(&doc).unwrap();
        assert_eq!(loaded.folders.len(), 1);
        assert_eq!(loaded.folders[0].id, "valid");
        assert_eq!(loaded.folders[0].name, "Aberturas");
        assert_eq!(loaded.folders[0].color, SessionColor::Amber);
        assert_eq!(loaded.collapsed_folders, BTreeSet::from(["valid".into()]));
    }

    #[test]
    fn grouping_packs_each_render_status_from_the_workspace() {
        let mut state = crate::fixtures::workspace_scene();
        let folder = create(&mut state, "Estudos", SessionColor::Blue);
        state.move_session(
            SessionKey::Review(state.workspace.reviews[0].key),
            Some(folder),
        );
        let mut seen = 0;
        for group in state.session_groups() {
            for slot in group.entries {
                let SessionEntry::Review(slot) = slot else {
                    continue;
                };
                let entry = slot
                    .get(&state.workspace.reviews)
                    .expect("grouped slot resolves in the same workspace");
                assert_eq!(slot.status(), state.render_status_for(entry));
                seen += 1;
            }
        }
        assert_eq!(
            seen,
            state.workspace.reviews.len(),
            "every session grouped exactly once"
        );
    }

    #[test]
    fn grouping_routes_by_folder_id_when_presentation_order_differs_from_id_order() {
        let mut state = crate::fixtures::workspace_scene();
        let first_folder = create(&mut state, "Primeira", SessionColor::Blue);
        let second_folder = create(&mut state, "Segunda", SessionColor::Amber);
        let first = state.workspace.reviews[0].key;
        let second = state.workspace.reviews[1].key;
        state.move_session(SessionKey::Review(first), Some(first_folder.clone()));
        state.move_session(SessionKey::Review(second), Some(second_folder.clone()));
        // Invert presentation order so the flat folder index cannot rely on ids
        // being already sorted.
        state.preferences.sessions.folders.reverse();
        assert_ne!(first_folder, second_folder);

        let groups = state.session_groups();
        let keys = |id: &str| {
            let group = groups
                .iter()
                .find(|group| group.folder.is_some_and(|folder| folder.id == id))
                .expect("folder group");
            review_keys(&state, &group.entries)
        };
        assert_eq!(keys(&first_folder), [first]);
        assert_eq!(keys(&second_folder), [second]);
    }

    #[test]
    fn games_join_folders_and_reorder_alongside_reviews() {
        let mut state = crate::fixtures::play_scene(2);
        let folder = create(&mut state, "Aberturas", SessionColor::Blue);
        let games: Vec<u64> = state.play.sessions.iter().map(|entry| entry.key).collect();
        let review = state.workspace.reviews[0].key;
        state.move_session(SessionKey::Review(review), Some(folder.clone()));
        state.move_session(SessionKey::Play(games[0]), Some(folder.clone()));
        state.move_session(SessionKey::Play(games[1]), Some(folder.clone()));

        let entries = |state: &State| {
            let group = state
                .session_groups()
                .into_iter()
                .find(|group| group.folder.as_ref().is_some_and(|f| f.id == folder))
                .expect("folder group");
            group
                .entries
                .iter()
                .map(|entry| match entry {
                    SessionEntry::Review(slot) => {
                        SessionKey::Review(state.workspace.reviews[slot.index()].key)
                    }
                    SessionEntry::Play(slot) => SessionKey::Play(state.play.sessions[*slot].key),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            entries(&state),
            [
                SessionKey::Review(review),
                SessionKey::Play(games[0]),
                SessionKey::Play(games[1]),
            ]
        );

        state.apply_session_drop(
            DragItem::Session(SessionKey::Play(games[1])),
            SessionDropTarget::Reorder(
                DragItem::Session(SessionKey::Play(games[0])),
                InsertSide::Before,
            ),
        );
        assert_eq!(
            entries(&state),
            [
                SessionKey::Review(review),
                SessionKey::Play(games[1]),
                SessionKey::Play(games[0]),
            ]
        );

        let target = state.session_drop_target(
            &DragItem::Session(SessionKey::Play(games[0])),
            &format!("session-folder-{folder}/play-session-{}", games[1]),
        );
        assert_eq!(
            target,
            Some(SessionDropTarget::Reorder(
                DragItem::Session(SessionKey::Play(games[1])),
                InsertSide::Before
            ))
        );

        state.move_session(SessionKey::Play(games[0]), None);
        assert!(state.session_folder(SessionKey::Play(games[0])).is_none());
        state.delete_folder(&folder);
        assert!(
            state
                .play
                .sessions
                .iter()
                .all(|entry| entry.folder_id.is_none())
        );
        assert!(state.session_folder(SessionKey::Play(games[1])).is_none());
    }

    #[test]
    fn unfiled_games_reorder_without_switching_the_active_match() {
        let mut state = crate::fixtures::play_scene(2);
        let first = state.play.sessions[0].key;
        let second = state.play.sessions[1].key;
        let active = state.play.active;
        assert_eq!(
            state.session_drop_target(
                &DragItem::Session(SessionKey::Play(first)),
                &format!("session-unfiled/play-session-{second}")
            ),
            Some(SessionDropTarget::Reorder(
                DragItem::Session(SessionKey::Play(second)),
                InsertSide::After
            ))
        );
        state.apply_session_drop(
            DragItem::Session(SessionKey::Play(first)),
            SessionDropTarget::Reorder(
                DragItem::Session(SessionKey::Play(second)),
                InsertSide::After,
            ),
        );
        let order: Vec<_> = state
            .session_groups()
            .last()
            .expect("unfiled group")
            .entries
            .iter()
            .filter_map(|entry| match entry {
                SessionEntry::Play(slot) => Some(state.play.sessions[*slot].key),
                SessionEntry::Review(_) => None,
            })
            .collect();
        assert_eq!(order, [second, first]);
        assert_eq!(state.play.active, active);
    }

    #[test]
    fn folder_colors_remain_visible_in_both_themes() {
        let contrast = |a: rune::Color, b: rune::Color| {
            let (a, b) = (a.luminance(), b.luminance());
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for appearance in [
            crate::state::Appearance::Dark,
            crate::state::Appearance::Light,
        ] {
            let kit = crate::theme::kit(appearance);
            let ui_theme = theme::kit_theme(&kit);
            for color in SessionColor::ALL
                .into_iter()
                .filter(|color| *color != SessionColor::None)
            {
                for surface in [kit.c.layer_01, kit.c.layer_02] {
                    assert!(
                        contrast(theme::session_swatch(color.slug(), ui_theme), surface) >= 2.0
                    );
                }
            }
        }
    }
}
