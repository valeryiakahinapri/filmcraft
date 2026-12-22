use super::*;

impl FilmcraftApp {
    fn workspaces_path(&self) -> Option<std::path::PathBuf> {
        self.session.prefs_path.as_ref().and_then(|p| p.parent()).map(|d| d.join(dock::WORKSPACES_FILE))
    }

    /// Keep the layout in use as the one to reopen with (`workspaces.json` ▸ `last`), so panel
    /// changes made without Save Changes to this Workspace survive a restart (#2421), and the
    /// mode in use as the one to reopen in (`lastMode`). Called when the app closes; a layout
    /// that does not validate, or is already remembered with the same mode, writes nothing.
    pub fn remember_layout(&mut self) {
        // closed before the first frame brought the workspace back: `ui` still holds the defaults
        if !self.workspace_restored {
            return;
        }
        let Ok(last) = dock::SavedWorkspace::new(&self.ui.workspace, &self.ui.dock) else { return };
        // the mode is a plain word in the file, as the workspaces' own names are
        let mode = match self.ui.mode {
            crate::state::Mode::Import => "Import",
            crate::state::Mode::Edit => "Edit",
            crate::state::Mode::Export => "Export",
        };
        if self.workspaces.last.as_ref() == Some(&last) && self.workspaces.current == self.ui.workspace && self.workspaces.last_mode.as_deref() == Some(mode) {
            return;
        }
        let mut next = self.workspaces.clone();
        // the workspace in use too: it is only recorded on a switch, and a launch that never
        // switched would otherwise not know which workspace the layout belongs to
        next.current = self.ui.workspace.clone();
        next.last = Some(last);
        next.last_mode = Some(mode.to_string());
        if let Err(e) = self.set_workspaces(next) {
            log::warn!("{e}");
        }
    }

    /// Drop the layout remembered for `workspace` (Reset to Saved Layout): the saved layout is the
    /// one to reopen with until the app closes again.
    pub fn forget_remembered_layout(&mut self, workspace: &str) -> Result<(), String> {
        if self.workspaces.last.as_ref().is_none_or(|l| l.name != workspace) {
            return Ok(());
        }
        let mut next = self.workspaces.clone();
        next.last = None;
        self.set_workspaces(next)
    }

    /// At launch, after the workspace in use came back: its remembered layout, when the one
    /// remembered belongs to it (a layout of another workspace, or one that does not read back,
    /// leaves the saved layout in place).
    pub(crate) fn restore_remembered_layout(&mut self, workspace: &str) {
        if let Some(saved) = self.workspaces.last.as_ref().filter(|l| l.name == workspace).and_then(dock::read_saved) {
            self.ui.dock = saved.layout().clone();
        }
    }

    /// Replace the saved workspaces and write them to the data directory.
    pub fn set_workspaces(&mut self, w: dock::WorkspacePrefs) -> Result<(), String> {
        if let Some(path) = self.workspaces_path() {
            w.save(&path).map_err(|e| format!("saving workspaces: {e}"))?;
        }
        self.workspaces = w;
        Ok(())
    }

    /// Turn whole-window fullscreen on or off: through the host hook when the host owns
    /// fullscreen (the browser's Fullscreen API — eframe's web backend drops the viewport
    /// command), else the viewport command the desktop backends implement.
    pub fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        if let Some(set) = self.hooks.set_fullscreen.as_mut() {
            set(on);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
        }
    }

    /// Whether the window is fullscreen: the host's own answer when it owns fullscreen, else the
    /// viewport's report.
    pub fn fullscreen(&self, ctx: &egui::Context) -> bool {
        if let Some(is) = self.hooks.fullscreen.as_ref() {
            return is();
        }
        ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
    }

    pub fn set_workspace(&mut self, name: &str) {
        self.ui.workspace = name.to_string();
        self.ui.dock = dock::saved_docking(&self.workspaces, name);
        // Closed-float entries refer to the previous layout; keep only the ones the new layout
        // does not contain, so they cannot go stale (`ui.layout.export` validates them).
        self.ui.closed_floating.retain(|(panel, _)| !self.ui.dock.contains(panel));
        self.dock_focus = None;
        self.ui.keys.maximized = None;
        if self.workspaces.current != name {
            let mut next = self.workspaces.clone();
            next.current = name.to_string();
            if let Err(e) = self.set_workspaces(next) {
                self.ui.status = e;
            }
        }
        if name == "Color" {
            self.ui.show_scopes = false;
        }
    }

    pub fn show_panel(&mut self, p: PanelKind) {
        // closed while floating: it floats again where it was (#1985); taken before the Timeline's
        // own restore below docks it
        let open = self.ui.dock.contains(&p);
        let refloat = match self.ui.closed_floating.iter().position(|(k, _)| *k == p) {
            Some(i) if !open => Some(self.ui.closed_floating.remove(i).1),
            _ => None,
        };
        if p == PanelKind::Timeline {
            self.ui.dock.restore_timeline();
        }
        if !self.ui.dock.contains(&p) {
            let near = match p {
                // a side panel beside Properties (or Essential Sound), never over the Program monitor
                PanelKind::TextToSpeech => [PanelKind::Properties, PanelKind::EssentialSound, PanelKind::EssentialGraphics]
                    .into_iter()
                    .find(|k| self.ui.dock.contains(k))
                    .unwrap_or(PanelKind::Program),
                PanelKind::LumetriColor | PanelKind::EssentialGraphics | PanelKind::EssentialSound | PanelKind::Properties => PanelKind::Program,
                PanelKind::Source
                | PanelKind::EffectControls
                | PanelKind::AudioClipMixer
                | PanelKind::Metadata
                | PanelKind::LumetriScopes
                | PanelKind::AudioTrackMixer
                | PanelKind::Text
                | PanelKind::Script
                | PanelKind::ReferenceMonitor
                | PanelKind::Timecode => PanelKind::Source,
                _ => PanelKind::Project,
            };
            self.ui.dock.open_near(p, near);
        }
        if let Some(rect) = refloat.filter(|r| r.iter().all(|v| v.is_finite())) {
            let rect = [rect[0], rect[1], rect[2].max(160.0), rect[3].max(120.0)];
            if let Err(e) = self.apply_dock(craft_behavior::dock::Action::float(p, dock::rect_of(rect))) {
                // refused (it is the only docked panel left): it stays docked, and its floating
                // place is kept rather than lost
                log::warn!("could not float {} again: {e}", p.id());
                self.ui.closed_floating.push((p, rect));
            }
        }
        let _ = self.apply_dock(craft_behavior::dock::Action::activate(p));
        self.ui.focused = p;
    }

    /// Reveal in Project: bring the Project panel forward, showing the bin that holds `item` with
    /// the search cleared, so the (already selected) item is on show.
    pub(crate) fn reveal_in_project(&mut self, item: filmcraft_project::ItemId) {
        // the bins on the way down to the item (bounded: a project file can nest bins arbitrarily deep)
        fn path(b: &filmcraft_project::Bin, item: filmcraft_project::ItemId, depth: usize, out: &mut Vec<u64>) -> bool {
            if depth > 256 {
                return false;
            }
            for c in &b.children {
                match c {
                    filmcraft_project::BinEntry::Item(i) if *i == item => return true,
                    filmcraft_project::BinEntry::Bin(inner) => {
                        out.push(inner.id.0);
                        if path(inner, item, depth + 1, out) {
                            return true;
                        }
                        out.pop();
                    }
                    _ => {}
                }
            }
            false
        }
        let mut bins = Vec::new();
        let found = path(&self.session.project.root, item, 0, &mut bins);
        // the list shows the whole tree: open the bins on the way. Icons and freeform show one bin
        // at a time: go into the one that holds the item.
        let list = self.session.prefs.project_panel.view.mode == filmcraft_engine::project_panel::ViewMode::List;
        self.ui.project_panel.bin = if list || !found { None } else { bins.last().copied() };
        if list {
            for b in bins {
                if !self.ui.expanded_bins.contains(&b) {
                    self.ui.expanded_bins.push(b);
                }
            }
        }
        self.ui.project_panel.active_tab = None;
        self.ui.project_panel.selected_bin = None;
        // the item's row may be below or above what the panel shows: it scrolls there (#4760)
        self.ui.project_panel.reveal = found.then_some(item.0);
        self.ui.project_search.clear();
        self.show_panel(PanelKind::Project);
    }
}
