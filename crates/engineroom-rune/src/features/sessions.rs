//! Sidebar organization shared by reviews and matches: order, folders,
//! drag and context menus. Session data itself stays with its owner.
use crate::session_style::{FolderEditor, SessionDrag, SessionKey};
use rune::{PointerPress, TextEdit};

pub struct SessionSidebar {
    /// Global visual order of reviews and games across every folder.
    /// Folder membership lives on each session; moves and closes prune this list.
    pub order: Vec<SessionKey>,
    pub(crate) order_dirty: bool,
    /// The session shown last, offered first on the start page.
    pub(crate) last_visited: Option<SessionKey>,
    pub(crate) revealed: Option<SessionKey>,
    pub(crate) presentation_revision: u64,
    pub drag: Option<SessionDrag>,
    /// Secondary-press target for the sidebar's context menu: session key and anchor point.
    pub menu: Option<(SessionKey, PointerPress)>,
    pub folder_menu: Option<(String, PointerPress)>,
    /// Anchor of the sidebar's own menu, opened away from any session.
    pub list_menu: Option<PointerPress>,
    /// The unfinished session whose closing waits for an answer.
    pub closing: Option<SessionKey>,
    pub folder_editor: Option<FolderEditor>,
    pub folder_name: TextEdit,
}

impl Default for SessionSidebar {
    fn default() -> Self {
        Self {
            order: Vec::new(),
            order_dirty: false,
            last_visited: None,
            revealed: None,
            presentation_revision: 0,
            drag: None,
            menu: None,
            folder_menu: None,
            list_menu: None,
            closing: None,
            folder_editor: None,
            folder_name: TextEdit::new(""),
        }
    }
}

impl SessionSidebar {
    pub(crate) fn order_mut(&mut self) -> &mut Vec<SessionKey> {
        self.order_dirty = true;
        &mut self.order
    }

    pub(crate) fn presentation_changed(&mut self) {
        self.presentation_revision = self.presentation_revision.wrapping_add(1);
    }

    /// Closes every transient sidebar overlay (navigation, selection).
    pub(crate) fn dismiss(&mut self) {
        self.drag = None;
        self.menu = None;
        self.closing = None;
        self.folder_editor = None;
        self.folder_menu = None;
        self.list_menu = None;
    }
    /// Ends a drag of `key`, if one is in progress.
    pub(crate) fn cancel_drag_of(&mut self, key: SessionKey) {
        if self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.item == crate::session_style::DragItem::Session(key))
        {
            self.drag = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_style::DragItem;

    #[test]
    fn closing_a_session_only_cancels_its_own_drag() {
        let mut sidebar = SessionSidebar {
            drag: Some(SessionDrag {
                item: DragItem::Session(SessionKey::Play(2)),
                point: [0.0, 0.0],
                target: None,
            }),
            ..SessionSidebar::default()
        };
        sidebar.cancel_drag_of(SessionKey::Review(2));
        assert!(sidebar.drag.is_some());
        sidebar.cancel_drag_of(SessionKey::Play(2));
        assert!(sidebar.drag.is_none());
    }
}
