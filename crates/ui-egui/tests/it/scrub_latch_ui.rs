//! The unified scrub latch (`scrub::ScrubLatch`): every scrub surface — not only the Timeline's
//! ruler — notes it while a live drag moves the playhead, and `scrub_tick` clears it on the pass
//! that releases the pointer. The web's scrub gating (half-resolution 15 fps Program previews and
//! the small frame-pump budget) keys off the latch, so a monitor's scrub bar and the Effect
//! Controls lanes must latch exactly like the ruler; a click that seeks once must not, because it
//! keeps its single full-quality request.

use crate::support::{Drive, Launch, builder, demo_session, driver, egui_rect};
use filmcraft_engine::Session;
use serde_json::json;

driver! {
    Driver;
    fn after_ok(&mut self) {
        self.frames(2);
    }
}

impl Driver {
    /// An empty 3V/3A sequence, frames 1/60 s apart: the ruler drags over empty time.
    fn empty_sequence() -> Self {
        let mut session = Session::default();
        session.execute("file.newProject", json!({"name": "latch"})).expect("project");
        session.execute("file.newSequence", json!({"name": "Latch", "video": 3, "audio": 3})).expect("sequence");
        Self::open(session, builder().with_step_dt(1.0 / 60.0))
    }

    /// A sequence with a four-second colour matte, so the Program's scrub bar has a span.
    fn with_clip() -> Self {
        let mut d = Self::empty_sequence();
        let session = &mut d.harness.state_mut().session;
        let r = session.execute("file.newColorMatte", json!({"color": "#3366ff", "width": 144, "height": 108, "seconds": 4.0})).unwrap();
        let item = r["item"].as_u64().unwrap();
        session.execute("file.newSequenceFromClip", json!({"items": [item]})).unwrap();
        d.frames(2);
        d
    }

    fn rect(&mut self, id: &str) -> egui::Rect {
        egui_rect(self.expect_rect(id))
    }

    fn send(&mut self, e: egui::Event) {
        self.harness.input_mut().events.push(e);
        self.frames(1);
    }

    fn press(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }
    }

    fn release(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }
    }

    /// Press on element `id`, drag across it one pointer move per frame, release. Asserts the
    /// latch's life cycle: nothing before the drag, live through the moves, clear on the release
    /// pass. Returns the playhead before and after the drag.
    fn drag_element(&mut self, id: &str, steps: usize) -> (filmcraft_time::Tick, filmcraft_time::Tick) {
        let r = self.rect(id);
        let y = r.center().y;
        let (from, to) = (egui::pos2(r.min.x + r.width() * 0.25, y), egui::pos2(r.min.x + r.width() * 0.75, y));
        let before = self.harness.state().session.playhead();
        self.send(egui::Event::PointerMoved(from));
        self.send(Self::press(from));
        assert!(!self.harness.state().scrubbing(), "the press alone does not latch a scrub");
        for k in 1..=steps {
            self.send(egui::Event::PointerMoved(from.lerp(to, k as f32 / steps as f32)));
        }
        assert!(self.harness.state().scrubbing(), "a live drag on {id} latched the scrub");
        let after = self.harness.state().session.playhead();
        self.send(Self::release(to));
        assert!(!self.harness.state().scrubbing(), "the release pass cleared the latch");
        (before, after)
    }
}

/// The Timeline's ruler: the original scrub surface, still on the latch.
#[test]
fn a_timeline_ruler_drag_latches_the_scrub() {
    let mut d = Driver::empty_sequence();
    let (before, after) = d.drag_element("timeline.ruler", 6);
    assert_ne!(before, after, "the drag moved the playhead");
}

/// The monitor's own scrub bar — the surface the Timeline-only gate used to miss: it latches too,
/// so the web's Program preview follows it at scrub quality exactly like a ruler drag.
#[test]
fn a_program_scrub_bar_drag_latches_the_scrub() {
    let mut d = Driver::with_clip();
    let (before, after) = d.drag_element("program.scrubBar", 6);
    assert_ne!(before, after, "the drag moved the playhead");
}

/// A click on the monitor's scrub bar seeks once and does not latch: it keeps its single
/// full-quality request instead of paying the scrub gate for a frame or two.
#[test]
fn a_program_scrub_bar_click_seeks_without_latching() {
    let mut d = Driver::with_clip();
    let r = d.rect("program.scrubBar");
    let at = egui::pos2(r.min.x + r.width() * 0.75, r.center().y);
    let before = d.harness.state().session.playhead();
    d.send(egui::Event::PointerMoved(at));
    d.send(Driver::press(at));
    d.send(Driver::release(at));
    assert_ne!(d.harness.state().session.playhead(), before, "the click sought");
    assert!(!d.harness.state().scrubbing(), "a click is not a drag: nothing latched");
}

/// The Effect Controls' clip lane: its scrub bar latches like the ruler.
#[test]
fn an_effect_controls_lane_drag_latches_the_scrub() {
    let mut d = Driver::open(demo_session(), builder().with_step_dt(1.0 / 60.0));
    let seq = d.exec("sequence.inspect", json!({}));
    let clip = seq["video"][0]["items"][0]["clip"].as_u64().expect("a clip in the demo sequence");
    d.exec("timeline.select", json!({"clips": [clip]}));
    d.ok("ui.panel.show", json!({"panel": "EffectControls"}));
    d.wait_for("effectControls.ruler");
    let (before, after) = d.drag_element("effectControls.ruler", 6);
    assert_ne!(before, after, "the drag moved the playhead");
}

/// The Effect Controls' transition timeline: its ruler latches like the Timeline's.
#[test]
fn a_transition_lane_drag_latches_the_scrub() {
    let mut d = Driver::open(demo_session(), builder().with_step_dt(1.0 / 60.0));
    let id = d.harness.state().session.active_sequence().unwrap().video_tracks[0].transitions[0].id.0;
    d.click(&format!("timeline.transition.{id}"));
    // Selecting a transition does not front the Effect Controls tab; the test asks for it.
    d.ok("ui.panel.show", json!({"panel": "EffectControls"}));
    d.wait_for("effectControls.transition.timeline.ruler");
    let (before, after) = d.drag_element("effectControls.transition.timeline.ruler", 6);
    assert_ne!(before, after, "the drag moved the playhead");
}
