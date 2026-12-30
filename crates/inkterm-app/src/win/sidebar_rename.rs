//! The inline rename of a sidebar row in one window (FR-SB-9, D-SB-w): the `NSTextField` editor
//! of `tab_editor.rs` is laid over the row's label (the tab bar's rename uses the same editor and
//! the same generation counter, so only one field is ever open). What to commit, where the field
//! sits and when it is dropped are pure functions in [`inkterm_core::sidebar::rename`]; only the glue to
//! the model and to the field is here.

use inkterm_workspace::view::Rect;
use inkterm_workspace::{Presentation, RowTarget};

use super::Win;
use crate::layout::tab::TabId;
use crate::layout::tree::PaneId;
use inkterm_core::sidebar::rename::{self as sidebar_rename, Now, Open};

impl Win {
    /// The label and the field rectangle of `target` as the sidebar shows it now: the row's text
    /// and where its label sits (`None` rect when the row is not fully in view). `None` when the
    /// sidebar has no such row (hidden, a strip, or scrolled out of the rows in view).
    fn sidebar_label_of(&self, pn: PaneId, target: RowTarget) -> Option<(String, Option<Rect>)> {
        self.sidebar_with_view(pn, |view| {
            let row = view.rows.iter().find(|r| r.target == target)?;
            let top = view
                .header
                .as_ref()
                .map_or(view.rect.y, |h| h.rect.y + h.rect.h);
            let bottom = view.rect.y + view.rect.h - self.hosts_ui.reserve();
            Some((
                row.label.clone(),
                sidebar_rename::label_rect(row.rect, row.indent, top, bottom),
            ))
        })
        .flatten()
    }

    /// Opens the inline rename of a sidebar row, starting at its current label (FR-SB-9). The
    /// hook of the menu item, the double-click and, later, the key. `false` when the row is gone,
    /// is too narrow for a field, or no editor opened.
    pub(crate) fn sidebar_begin_rename(&mut self, target: RowTarget) -> bool {
        if !self.sidebar_row_exists(target)
            || self.model.sidebar_presentation() != Presentation::Expanded
        {
            return false;
        }
        // A row out of view is scrolled in first (once, one redraw), then edited.
        if let Some(scroll) = self.sidebar_reveal_scroll(target)
            && (scroll - self.sidebar_paint.scroll()).abs() > f64::EPSILON
        {
            self.sidebar_paint.set_scroll(scroll);
            self.window.request_redraw();
        }
        let Some((text, Some(field))) = self.sidebar_label_of(self.panes.active_id(), target)
        else {
            return false;
        };
        // One editor at a time: a tab bar rename or an earlier row rename ends first.
        self.close_tab_editor();
        self.tab_rename = None;
        self.sidebar_rename = None;
        if !self.open_editor_at((field.x, field.y, field.w, field.h), &text) {
            return false;
        }
        self.sidebar_rename = Some(Open {
            target,
            structure: self.model.sidebar_structure(),
            rect: field,
            label: sidebar_rename::label_key(&text),
        });
        self.force_frame = true;
        self.window.request_redraw();
        true
    }

    /// Drops the open row rename if the world it was opened in changed (FR-SB-9): the row is gone,
    /// the structure moved, the sidebar hides, the window lost the keys, or the row scrolled out.
    pub(crate) fn validate_sidebar_rename(&mut self, pn: PaneId) {
        let Some(open) = self.sidebar_rename else {
            return;
        };
        let now = Now {
            exists: self.sidebar_row_exists(open.target),
            structure: self.model.sidebar_structure(),
            rect: self.sidebar_label_of(pn, open.target).and_then(|(_, r)| r),
            expanded: self.model.sidebar_presentation() == Presentation::Expanded,
            key: self.focused,
        };
        if let Some(reason) = sidebar_rename::cancel_reason(&open, &now) {
            tracing::debug!(?reason, "sidebar rename: dropped");
            self.cancel_sidebar_rename();
        }
    }

    /// Ends an open row rename without a change; `false` when none was open.
    pub(crate) fn cancel_sidebar_rename(&mut self) -> bool {
        if self.sidebar_rename.is_none() {
            return false;
        }
        self.cancel_tab_rename()
    }

    /// Enter in the field: stores `text` on the row. Empty returns the row to its automatic name;
    /// a row that is gone or a structure that moved since the editor opened takes nothing.
    pub(crate) fn commit_sidebar_rename(&mut self, open: Open, text: &str) -> bool {
        let exists = self.sidebar_row_exists(open.target);
        let structure = self.model.sidebar_structure();
        if !sidebar_rename::commit_applies(&open, exists, structure) {
            return false;
        }
        // The field still shows the label it opened with: nothing is stored.
        if sidebar_rename::commit_unchanged(&open, text) {
            return false;
        }
        let name = sidebar_rename::committed_name(text);
        let done = match open.target {
            RowTarget::Space(space) => self
                .model
                .rename_space(space, name.as_deref().unwrap_or_default()),
            RowTarget::Tab(tab) => self.model.rename_tab(TabId(tab.get()), name.as_deref()),
            RowTarget::Pane(pane) => match self.pane_mut(PaneId(pane.get())) {
                Some(p) => {
                    p.name = name;
                    true
                }
                None => false,
            },
        };
        // A label changed: the sidebar's view, its window title and its deadline follow.
        self.sidebar_changed(self.panes.active_id());
        self.force_frame = true;
        self.window.request_redraw();
        done
    }
}
