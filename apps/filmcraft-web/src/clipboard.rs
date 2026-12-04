//! Pasted media on the web: images and copied files reach the timeline and the Project panel.
//!
//! eframe's web backend delivers only the *text* of a paste event to egui, so a screenshot
//! copied in another app (or files copied in the file manager) would paste as nothing. This
//! module owns the paste events that carry files: they are registered like dropped files and
//! run through the same `edit.pasteMedia` the desktop app's clipboard uses — placed on the
//! Timeline at the playhead when it has the focus, imported into the shown bin otherwise, with
//! the same automatic 480p proxy a dropped file gets. Text-only pastes are left to eframe, and
//! `prevent_default` + `stop_propagation` keep the browser (and eframe) from also inserting the
//! file's text form.
//!
//! `edit.pasteMedia` reads its files synchronously, and a Blob-backed virtual file answers its
//! first read with "still loading" — so the command runs in the same pending-retry loop the
//! drop path uses (`import.rs`'s `import_path`): while the reads it needs are still fetching,
//! the loop yields, lets the chunk fetchers run, and tries the command again.

use filmcraft_ui_egui::dock::PanelKind;
use serde_json::{Value, json};
use std::cell::Cell;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

thread_local! {
    static _PASTE: Closure<dyn FnMut(web_sys::ClipboardEvent)> = Closure::new(on_paste);
    static _KEYDOWN: Closure<dyn FnMut(web_sys::KeyboardEvent)> = Closure::new(on_keydown);
    /// Shift was held at the last V keydown: Paste Insert (Shift+Ctrl+V) pastes between clips.
    /// The paste event itself carries no modifier state, so the keydown is where it is read.
    static INSERT: Cell<bool> = const { Cell::new(false) };
}

fn on_keydown(event: web_sys::KeyboardEvent) {
    if event.key().eq_ignore_ascii_case("v") {
        INSERT.with(|insert| insert.set(event.shift_key()));
    }
}

/// A paste event with files on it: an image (a screenshot, an image copied in a browser — the
/// name the browser gives it may be `image.png`) or the files a file manager copied. One paste,
/// one `edit.pasteMedia`.
fn on_paste(event: web_sys::ClipboardEvent) {
    let Some(data) = event.clipboard_data() else { return };
    let Some(listed) = data.files() else { return };
    let mut files = Vec::with_capacity(listed.length() as usize);
    for i in 0..listed.length() {
        if let Some(file) = listed.get(i) {
            files.push(file);
        }
    }
    if files.is_empty() {
        return; // a text paste: eframe's own listener hands it to egui
    }
    event.prevent_default();
    event.stop_propagation();
    let insert = INSERT.with(Cell::get);
    wasm_bindgen_futures::spawn_local(async move {
        // Register and prewarm first (the container index, exactly like a dropped file), keep the
        // recovery copy, then paste from the UI thread once the paths exist.
        let mut paths = Vec::with_capacity(files.len());
        for file in &files {
            let path = crate::fs::register_blob(&file.name(), file.clone().into());
            crate::import::prewarm(&path, file.size() as u64).await;
            crate::recovery::keep_media(&path, file);
            paths.push(path.clone());
        }
        let mut placed: Option<Result<Value, String>> = None;
        for _ in 0..2000 {
            let paths = paths.clone();
            let (r, pending) = crate::import::on_ui(move |w, _| {
                let params = json!({
                    "paths": paths,
                    "insert": insert,
                    "place": w.app.ui.focused == PanelKind::Timeline,
                    "bin": w.app.import_bin().0,
                });
                let _ = filmcraft_media::pending::take();
                let r = w.app.session.execute("edit.pasteMedia", params).map_err(|e| e.to_string());
                (r, filmcraft_media::pending::take())
            })
            .await;
            // A Blob read that is still fetching leaves the command failed (an error, or an
            // import that swallowed its errors into an empty result) with reads pending: yield to
            // the chunk fetchers and run the paste again. Anything else is the answer.
            let retry = pending
                && match &r {
                    Err(_) => true,
                    Ok(v) => v.get("items").and_then(Value::as_array).is_some_and(|a| a.is_empty()),
                };
            if !retry {
                placed = Some(r);
                break;
            }
            crate::fs::idle().await;
        }
        match placed {
            Some(Ok(v)) => {
                // The pasted file gets the same automatic 480p proxy a dropped file gets. The
                // proxy is per file, and one paste of many files has no per-file item mapping,
                // so only the common single-file paste attaches one.
                let items: Vec<u64> = v.get("items").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                if items.is_empty() || files.len() != 1 {
                    return;
                }
                let path = paths[0].clone();
                let file = files[0].clone();
                crate::import::auto_proxies(&path, &file, &items).await;
            }
            Some(Err(error)) => crate::post(move |w, _| w.app.status(error)),
            None => crate::post(move |w, _| w.app.status("the pasted media was still loading after 2000 tries".to_string())),
        }
    });
}

/// Install the paste listener on the window, in the capture phase: it runs before eframe's own
/// document-level listener, so a media paste can be taken over whole. Returns an error only if
/// there is no window to listen on.
pub fn install() -> Result<(), wasm_bindgen::JsValue> {
    let Some(window) = web_sys::window() else {
        return Err("browser window is unavailable".into());
    };
    let options = web_sys::AddEventListenerOptions::new();
    options.set_capture(true);
    let paste = _PASTE.with(|c| c.as_ref().unchecked_ref::<js_sys::Function>().clone());
    let keydown = _KEYDOWN.with(|c| c.as_ref().unchecked_ref::<js_sys::Function>().clone());
    window.add_event_listener_with_callback_and_add_event_listener_options("paste", &paste, &options)?;
    window.add_event_listener_with_callback_and_add_event_listener_options("keydown", &keydown, &options)?;
    Ok(())
}
