//! The embedded app: the Import stage's header entry can be hidden (the web build's host hands it
//! the project, so project construction is not an entry point), and `?player` mode is a preview
//! player — the Program monitor and its transport, and nothing of the editor.

use std::sync::mpsc::{Sender, channel};

use egui_kittest::Harness;
use filmcraft_engine::Session;
use filmcraft_ui_egui::FilmcraftApp;
use filmcraft_ui_egui::control::ControlRequest;
use serde_json::{Value, json};

struct Driver {
    harness: Harness<'static, FilmcraftApp>,
    tx: Sender<ControlRequest>,
}

impl Driver {
    fn demo() -> Self {
        let mut session = Session::default();
        session.execute("file.openDemoProject", json!({})).expect("demo project");
        let (tx, rx) = channel();
        let app = FilmcraftApp::new(session).with_control(rx);
        let harness = Harness::builder().with_size(egui::vec2(1600.0, 980.0)).with_max_steps(10_000).build_eframe(move |_cc| app);
        let mut d = Driver { harness, tx };
        d.frames(4);
        d
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let ctx = self.harness.ctx.clone();
            let mut raw = std::mem::take(self.harness.input_mut());
            eframe::App::raw_input_hook(self.harness.state_mut(), &ctx, &mut raw);
            *self.harness.input_mut() = raw;
            self.harness.step();
        }
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let (req, reply) = ControlRequest::new(method, params.clone());
        self.tx.send(req).expect("control channel");
        for _ in 0..600 {
            self.frames(1);
            if let Ok(r) = reply.try_recv() {
                assert_eq!(r["ok"], true, "{method} {params}: {r}");
                return r["result"].clone();
            }
        }
        panic!("no reply to {method} {params}");
    }
    fn has(&mut self, id: &str) -> bool {
        self.frames(2);
        let ids = self.ok("ui.elements", json!({"prefix": id}));
        ids.as_array().expect("elements").iter().any(|e| e["id"].as_str() == Some(id))
    }
    fn any(&mut self, prefix: &str) -> bool {
        self.frames(2);
        let ids = self.ok("ui.elements", json!({"prefix": prefix}));
        !ids.as_array().expect("elements").is_empty()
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
