//! Browser-level fullscreen for the web build.
//!
//! eframe's web backend does not implement `ViewportCommand::Fullscreen`, so the app's Full
//! screen button and `window.toggleFullScreen` would be silent no-ops. The [`HostHooks`]
//! fullscreen pair is wired to the browser's Fullscreen API here: the *canvas* is the element
//! that goes fullscreen, `fullscreenchange` keeps the app's idea of the state current (Esc and
//! the browser's own controls change it without asking), and a rejected request — an iframe
//! without `allowfullscreen`, the document not being allowed — is logged instead of failing
//! silently. The packaging README already tells hosts to embed with `allow="fullscreen"
//! allowfullscreen`.
//!
//! [`HostHooks`]: filmcraft_ui_egui::hooks::HostHooks

use filmcraft_ui_egui::FilmcraftApp;
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

thread_local! {
    static FULLSCREEN: Cell<bool> = const { Cell::new(false) };
    static CANVAS: RefCell<Option<web_sys::HtmlCanvasElement>> = const { RefCell::new(None) };
    static _CLOSURE: Closure<dyn FnMut()> = Closure::new(on_change);
}

fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|w| w.document())
}

/// `fullscreenchange`: the browser — Esc, its own controls, the OS — can leave fullscreen
/// without the app asking; this is the one place the truth arrives.
fn on_change() {
    let on = document().is_some_and(|d| d.fullscreen_element().is_some());
    FULLSCREEN.with(|f| f.set(on));
    crate::repaint();
}

/// Remember the canvas `start()` was given; it is the element fullscreen is asked for, and the
/// state listener goes on the document once.
pub fn set_canvas(canvas: web_sys::HtmlCanvasElement) {
    CANVAS.with_borrow_mut(|c| *c = Some(canvas));
    if let Some(d) = document() {
        let f = _CLOSURE.with(|c| c.as_ref().unchecked_ref::<js_sys::Function>().clone());
        let _ = d.add_event_listener_with_callback("fullscreenchange", &f);
    }
}

/// Install the host hooks the UI calls for whole-window fullscreen.
pub fn install_hooks(app: &mut FilmcraftApp) {
    app.hooks.set_fullscreen = Some(Box::new(|on: bool| set(on)));
    app.hooks.fullscreen = Some(Box::new(is));
}

/// Whether the app's canvas is fullscreen.
pub fn is() -> bool {
    FULLSCREEN.with(Cell::get)
}

/// Ask for fullscreen (the canvas) or leave it. A request the browser refuses — embedded without
/// `allowfullscreen`, or refused by the platform — is logged (the binding is synchronous; what
/// the promise would have said arrives, or does not, as `fullscreenchange`); the state stays as
/// `fullscreenchange` left it, so the button retries rather than showing a wrong icon.
pub fn set(on: bool) {
    let Some(doc) = document() else { return };
    if on {
        if is() {
            return;
        }
        let canvas = CANVAS.with_borrow(Clone::clone);
        match canvas {
            Some(canvas) => {
                if let Err(e) = canvas.request_fullscreen() {
                    log::warn!("fullscreen was refused by the browser ({e:?}); embed with allowfullscreen");
                    crate::set_info("fullscreenRefused", serde_json::json!(true));
                }
            }
            None => log::warn!("fullscreen: the canvas is not known (start() was not given it)"),
        }
    } else if doc.fullscreen_element().is_some() {
        doc.exit_fullscreen();
    }
}
