//! The embedded app: the Import stage's header entry can be hidden (the web build's host hands it
//! the project, so project construction is not an entry point), and `?player` mode is a preview
//! player — the Program monitor and its transport, and nothing of the editor.

use serde_json::json;

use crate::support::{Drive, Launch, driver};

driver!(Driver);

impl Driver {
    /// The demo project in the usual window, on the shared harness (headless framework installed).
    fn demo() -> Self {
        <Self as Launch>::demo()
    }

    fn any(&mut self, prefix: &str) -> bool {
        self.frames(2);
        !self.ids(prefix).is_empty()
    }
}

/// The Import stage's entry disappears from the header when the host hides it — the other stages
/// stay — and comes back when it is asked for again.
#[test]
fn the_import_stage_entry_can_be_hidden() {
    let mut d = Driver::demo();
    assert!(d.has("header.stage.import"), "the stage entry is there by default");
    d.ok("ui.set", json!({"showImportStage": false}));
    assert!(!d.has("header.stage.import"), "hidden: no entry");
    assert!(d.has("header.stage.edit"), "the other stages stay");
    assert!(d.has("header.stage.export"));
    d.ok("ui.set", json!({"showImportStage": true}));
    assert!(d.has("header.stage.import"), "back when asked for");
}

/// With the entry hidden, Import mode is not a screen of this app: the workspace the user was in
/// keeps showing (the Program monitor stays drawn), instead of the Import screen that has none.
#[test]
fn a_hidden_import_stage_does_not_strand_the_user_on_its_screen() {
    let mut d = Driver::demo();
    assert!(d.any("program."), "the demo project shows the Program monitor");
    d.ok("ui.set", json!({"showImportStage": false, "mode": "import"}));
    assert!(d.any("program."), "Import with the entry hidden keeps the editor's screen");
    assert!(!d.has("header.stage.import"));
    d.ok("ui.set", json!({"showImportStage": true}));
    d.ok("ui.set", json!({"mode": "import"}));
    assert!(!d.any("program."), "the Import screen itself has no Program monitor");
}

/// Player mode is the preview player: the Program monitor and its transport fill the window —
/// no header, no Timeline — and the transport still drives playback.
#[test]
fn player_mode_is_a_monitor_and_nothing_else() {
    let mut d = Driver::demo();
    assert!(d.has("header.stage.edit"), "the editor is there by default");
    d.harness.state_mut().ui.player_mode = true;
    d.frames(2);
    assert!(d.has("program.picture"), "the Program monitor fills the window");
    assert!(!d.has("header.stage.edit"), "no header in the player");
    assert!(!d.any("timeline."), "no Timeline in the player");
    // the monitor's transport is the player's: play and stop answer
    let playing = d.ok("ui.playback", json!({"action": "play"}));
    assert_eq!(playing["playing"], true);
    let stopped = d.ok("ui.playback", json!({"action": "stop"}));
    assert_eq!(stopped["playing"], false);
}
