//! The dock card geometry: every group's card — the tab strip plus the body that craft-ui
//! frames as one rectangle — is rounded by the card pass at the GROUP's frame, not at the
//! panel padding inside it, and the ≡ panel menu button sits at the strip's right end.
//!
//! The v0.21.0 re-port once measured the card from the padded body (the outline cut through
//! the tab strip and the corner masks ate its corners), and the header hook once drew the ≡
//! at the strip's left, where v0.21.0 lays the host's header items out; both are pinned here.

use serde_json::json;

use crate::support::{Drive, Launch, builder, demo_session, driver, painted_texts, with_snapshots};

driver!(Driver);

impl Driver {
    fn demo() -> Self {
        Self::open(demo_session(), with_snapshots(builder()))
    }
}

/// Every shape in paint order, `Shape::Vec` flattened.
fn flatten<'a>(shape: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| flatten(shape, out)),
        _ => out.push(shape),
    }
}

/// The card outline the pass draws: a closed path stroked 1pt, wide and tall enough to be a
/// whole group's card, around `at`.
fn card_outline_at(shapes: &[&egui::Shape], at: egui::Pos2) -> Option<egui::Rect> {
    shapes
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::Path(path)
                if path.stroke.width == 1.0
                    && path.visual_bounding_rect().width() > 100.0
                    && path.visual_bounding_rect().height() > 60.0
                    && path.points.first().is_some_and(|p| path.points.last() == Some(p))
                    && path.visual_bounding_rect().contains(at) =>
            {
                Some(path.visual_bounding_rect())
            }
            _ => None,
        })
        .next_back()
}

#[test]
fn cards_round_the_group_frame_and_the_menu_button_ends_the_strip() {
    let mut d = Driver::demo();
    d.ok("ui.set", json!({"workspace": "Editing"}));
    // The group fronts Source by default; the Effect Controls body only draws as the active tab.
    d.ok("ui.panel.show", json!({"panel": "EffectControls"}));
    d.frames(3);
    // A body of each kind first: a padded tool panel, the document viewer, the Timeline
    // document panel and the tall bin column — its body, its group's tab and the ≡ button.
    let mut seen = Vec::new();
    for panel in ["EffectControls", "Program", "Timeline", "Project"] {
        let body = d.element_rect(&format!("panel.{panel}")).unwrap_or_else(|| panic!("the {panel} body draws"));
        let tab = d.element_rect(&format!("panel.tab.{panel}")).unwrap_or_else(|| panic!("the {panel} group's tab draws"));
        let menu = d.element_rect(&format!("panel.menu.{panel}")).unwrap_or_else(|| panic!("the {panel} menu button draws"));
        seen.push((panel, body, tab, menu));
    }
    // The narrow tool rails carry no menu button: a card too narrow for both would put it on
    // the grip band the rails are dragged by.
    assert!(d.element_rect("panel.menu.Tools").is_none() && d.element_rect("panel.menu.AudioMeters").is_none(), "the narrow rails show no menu button");
    let texts = painted_texts(&d.harness).iter().map(|t| t.galley.text().to_string()).collect::<Vec<_>>();
    let mut shapes = Vec::new();
    for shape in &d.harness.output().shapes {
        flatten(&shape.shape, &mut shapes);
    }
    for (panel, body, tab, menu) in seen {
        let card = card_outline_at(&shapes, egui::pos2(body[0] as f32 + body[2] as f32 / 2.0, body[1] as f32 + body[3] as f32 / 2.0))
            .unwrap_or_else(|| panic!("the {panel} group's card outline draws"));
        // The card is the group's frame: its top is the tab strip's top, not the padded body's
        // (the body sits the strip plus the panel padding below the strip's top), and it spans
        // past the body's sides by that padding.
        assert!((card.min.y - tab[1] as f32).abs() <= 1.5, "{panel}: the card top {:.1} must meet the strip top {:.1}", card.min.y, tab[1]);
        assert!(card.min.x < body[0] as f32, "{panel}: the card left {:.1} spans past the padded body's {:.1}", card.min.x, body[0]);
        assert!(card.max.x > (body[0] + body[2]) as f32, "{panel}: the card right {:.1} spans past the padded body's {:.1}", card.max.x, body[0] + body[2]);
        // The ≡ panel menu button ends the strip: its room is the strip's last MENU_W points,
        // at the card's right edge — not at the strip's left, where v0.21.0 lays the host's
        // header items.
        assert!(
            ((card.max.x - 26.0)..=card.max.x).contains(&(menu[0] as f32)) && menu[0] + menu[2] <= card.max.x as f64 + 1.0,
            "{panel}: the menu button at x {:.0}..{:.0} ends the card at {:.0}",
            menu[0],
            menu[0] + menu[2],
            card.max.x
        );
        assert!(
            menu[1] >= card.min.y as f64 && menu[1] + menu[3] <= card.min.y as f64 + 28.0 + 4.0,
            "{panel}: the menu button y {:.0}..{:.0} sits in the strip at {:.0}",
            menu[1],
            menu[1] + menu[3],
            card.min.y
        );
    }
    assert!(texts.iter().any(|t| t == "Main Edit"), "the Timeline's group tab draws");
}
