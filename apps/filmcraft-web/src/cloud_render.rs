//! The browser side of the cloud render queue: `filmcraft.cloudRender` for the host page and the
//! [`HostHooks::cloud_render`] the export panel calls. Both talk to the cloud workspace service's
//! render API; the queue snapshot is refreshed in the background (about once a second while the
//! export mode is open), so a UI read is a cached value and never a blocking request.
//!
//! A submit sends the project document and the export settings, plus the media map — every
//! virtual path the project names, by the cloud asset it came from ([`crate::cloud::media_map`]).
//! The service rewrites those paths to its stored files and runs FilmCraft's CLI on its host: the
//! browser's own encoders (WebCodecs H.264 only) are not involved, which is also how H.265 and
//! GPU rendering become available.

use std::cell::{Cell, RefCell};

use filmcraft_ui_egui::{CloudRenderRequest, FilmcraftApp};
use serde_json::{Value, json};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

/// How long a list snapshot is served before a refresh is asked for.
const REFRESH_MS: f64 = 1000.0;

thread_local! {
    /// The last queue snapshot (`Array` of job objects), `Null` before the first answer.
    static CACHE: RefCell<Value> = const { RefCell::new(Value::Null) };
    /// The service's capabilities, asked once per session and again after a failure.
    static CAPABILITIES: RefCell<Value> = const { RefCell::new(Value::Null) };
    /// When the last refresh started (`Date.now()`).
    static REFRESHED_AT: Cell<f64> = const { Cell::new(0.0) };
    /// Whether a refresh is in flight.
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

/// Install `window.filmcraft.cloudRender`: the host page's side of the queue.
pub fn install(filmcraft: &js_sys::Object) -> Result<(), JsValue> {
    let api = js_sys::Object::new();
    set_fn(
        &api,
        "capabilities",
        Closure::<dyn Fn() -> js_sys::Promise>::new(|| future_to_promise(async { json_to_js(&capabilities().await) })).into_js_value(),
    )?;
    set_fn(
        &api,
        "submit",
        Closure::<dyn Fn(JsValue) -> js_sys::Promise>::new(|options: JsValue| {
            future_to_promise(async move {
                let options = js_to_json(&options)?;
                let project =
                    options.get("project").and_then(Value::as_str).ok_or_else(|| js_error("submit needs the project document as a string"))?.to_string();
                let settings = options.get("settings").cloned().unwrap_or_else(|| json!({}));
                let name = options.get("name").and_then(Value::as_str).unwrap_or("Render").to_string();
                let media = crate::cloud::media_map_for(&project);
                let job = post_render(&project, &settings, &name, media).await?;
                json_to_js(&job)
            })
        })
        .into_js_value(),
    )?;
    set_fn(
        &api,
        "list",
        Closure::<dyn Fn() -> js_sys::Promise>::new(|| {
            future_to_promise(async {
                refresh().await;
                json_to_js(&snapshot())
            })
        })
        .into_js_value(),
    )?;
    set_fn(
        &api,
        "get",
        Closure::<dyn Fn(String) -> js_sys::Promise>::new(|id: String| {
            future_to_promise(async move {
                let value = fetch_json(&format!("{}{RENDER_PATH}/{id}", base_url()), "GET", None).await?;
                json_to_js(&value)
            })
        })
        .into_js_value(),
    )?;
    set_fn(
        &api,
        "cancel",
        Closure::<dyn Fn(String) -> js_sys::Promise>::new(|id: String| {
            future_to_promise(async move {
                let value = fetch_json(&format!("{}{RENDER_PATH}/{id}/cancel", base_url()), "POST", None).await?;
                refresh().await;
                json_to_js(&value)
            })
        })
        .into_js_value(),
    )?;
    set_fn(
        &api,
        "remove",
        Closure::<dyn Fn(String) -> js_sys::Promise>::new(|id: String| {
            future_to_promise(async move {
                fetch_json(&format!("{}{RENDER_PATH}/{id}", base_url()), "DELETE", None).await?;
                refresh().await;
                Ok(JsValue::UNDEFINED)
            })
        })
        .into_js_value(),
    )?;
    set_fn(
        &api,
        "download",
        Closure::<dyn Fn(String) -> js_sys::Promise>::new(|id: String| {
            future_to_promise(async move {
                download(&id).await?;
                Ok(JsValue::UNDEFINED)
            })
        })
        .into_js_value(),
    )?;
    set_fn(
        &api,
        "events",
        Closure::<dyn Fn(String, js_sys::Function) -> Result<JsValue, JsValue>>::new(|id: String, listener: js_sys::Function| {
            // The browser's EventSource reconnects itself; the listener gets each status event's JSON.
            let source = web_sys::EventSource::new(&format!("{}{RENDER_PATH}/{id}/events", base_url()))?;
            let closure = Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
                let data = event.data().as_string().unwrap_or_default();
                let value = serde_json::from_str::<Value>(&data).unwrap_or(Value::Null);
                let _ = listener.call1(&JsValue::NULL, &json_to_js(&value).unwrap_or(JsValue::UNDEFINED));
            });
            source.set_onmessage(Some(closure.as_ref().unchecked_ref()));
            closure.forget();
            Ok(source.into())
        })
        .into_js_value(),
    )?;
    js_sys::Reflect::set(filmcraft, &"cloudRender".into(), &api)?;
    Ok(())
}

/// Give the app the hook its export panel calls.
pub fn install_hooks(app: &mut FilmcraftApp) {
    app.hooks.cloud_render = Some(Box::new(handle));
}

/// The UI's requests: everything reads the cache, and the network work happens in the background.
fn handle(request: CloudRenderRequest) -> Result<Value, String> {
    match request {
        CloudRenderRequest::Capabilities => {
            let cached = CAPABILITIES.with(|value| value.borrow().clone());
            if !cached.is_null() {
                return Ok(cached);
            }
            spawn_refresh_capabilities();
            Ok(Value::Null)
        }
        CloudRenderRequest::List => {
            let now = js_sys::Date::now();
            if now - REFRESHED_AT.with(Cell::get) > REFRESH_MS {
                spawn_refresh();
            }
            Ok(snapshot())
        }
        CloudRenderRequest::Submit { project, settings, name } => {
            let media = crate::cloud::media_map_for(&project);
            wasm_bindgen_futures::spawn_local(async move {
                if let Err(error) = post_render(&project, &settings, &name, media).await {
                    // The failed submit shows up in the queue as a failed job, so the panel says why.
                    let error = js_error_text(&error);
                    CACHE.with(|cache| {
                        let mut list = cache.borrow().as_array().cloned().unwrap_or_default();
                        list.push(json!({
                            "id": format!("local-{}", js_sys::Date::now()),
                            "name": name,
                            "status": "failed",
                            "error": format!("cloud render could not be submitted: {error}"),
                            "createdAt": js_sys::Date::now() as u64,
                            "bytes": 0,
                            "format": settings["format"].as_str().unwrap_or("h264"),
                        }));
                        *cache.borrow_mut() = Value::Array(list);
                    });
                }
            });
            Ok(json!({"submitted": true}))
        }
        CloudRenderRequest::Remove { id } => {
            if id.starts_with("local-") {
                CACHE.with(|cache| {
                    let mut list = cache.borrow().as_array().cloned().unwrap_or_default();
                    list.retain(|job| job["id"] != id.as_str());
                    *cache.borrow_mut() = Value::Array(list);
                });
                return Ok(Value::Null);
            }
            wasm_bindgen_futures::spawn_local(async move {
                let _ = fetch_json(&format!("{}{RENDER_PATH}/{id}", base_url()), "DELETE", None).await;
                spawn_refresh();
            });
            Ok(Value::Null)
        }
        CloudRenderRequest::Download { id } => {
            wasm_bindgen_futures::spawn_local(async move {
                if let Err(error) = download(&id).await {
                    log::warn!("cloud render download {id}: {}", js_error_text(&error));
                }
            });
            Ok(Value::Null)
        }
    }
}

fn snapshot() -> Value {
    CACHE.with(|cache| cache.borrow().clone())
}

fn spawn_refresh() {
    if REFRESHING.with(|cell| cell.replace(true)) {
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        refresh().await;
        REFRESHING.with(|cell| cell.set(false));
    });
}

fn spawn_refresh_capabilities() {
    wasm_bindgen_futures::spawn_local(async {
        let value = fetch_json(&format!("{}{CAPABILITIES_PATH}", base_url()), "GET", None).await.unwrap_or_else(|_| json!({"render": false}));
        CAPABILITIES.with(|cell| *cell.borrow_mut() = value);
    });
}

async fn refresh() {
    if let Ok(value) = fetch_json(&format!("{}{RENDER_PATH}", base_url()), "GET", None).await {
        CACHE.with(|cache| *cache.borrow_mut() = value);
    }
    REFRESHED_AT.with(|cell| cell.set(js_sys::Date::now()));
}

async fn capabilities() -> Value {
    let cached = CAPABILITIES.with(|value| value.borrow().clone());
    if !cached.is_null() {
        return cached;
    }
    let value = fetch_json(&format!("{}{CAPABILITIES_PATH}", base_url()), "GET", None).await.unwrap_or_else(|_| json!({"render": false}));
    CAPABILITIES.with(|cell| *cell.borrow_mut() = value.clone());
    value
}

async fn post_render(project: &str, settings: &Value, name: &str, media: std::collections::BTreeMap<String, String>) -> Result<Value, JsValue> {
    let body = json!({"project": project, "settings": settings, "name": name, "media": media});
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    let headers = web_sys::Headers::new()?;
    headers.set("Content-Type", "application/json")?;
    init.set_headers(&headers);
    init.set_body(&js_sys::JSON::stringify(&json_to_js(&body)?)?.into());
    let response = fetch(&format!("{}{RENDER_PATH}", base_url()), &init).await?;
    let value = response_value(response).await?;
    spawn_refresh();
    Ok(value)
}

async fn download(id: &str) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or_else(|| js_error("browser window is unavailable"))?;
    let response = fetch(&format!("{}{RENDER_PATH}/{id}/file", base_url()), &web_sys::RequestInit::new()).await?;
    if !response.ok() {
        let status = response.status();
        let text = JsFuture::from(response.text()?).await?.as_string().unwrap_or_default();
        return Err(js_error(&format!("cloud render download returned HTTP {status}: {text}")));
    }
    let blob = JsFuture::from(response.blob()?).await?.dyn_into::<web_sys::Blob>()?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let document = window.document().ok_or_else(|| js_error("document is unavailable"))?;
    let anchor = document.create_element("a")?.dyn_into::<web_sys::HtmlAnchorElement>()?;
    anchor.set_href(&url);
    anchor.set_download(&format!("render-{id}.mp4"));
    anchor.set_attribute("style", "display:none")?;
    document.body().ok_or_else(|| js_error("document body is unavailable"))?.append_child(anchor.as_ref())?;
    anchor.click();
    anchor.remove();
    web_sys::Url::revoke_object_url(&url)?;
    Ok(())
}

async fn fetch_json(url: &str, method: &str, body: Option<&Value>) -> Result<Value, JsValue> {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    if let Some(body) = body {
        let headers = web_sys::Headers::new()?;
        headers.set("Content-Type", "application/json")?;
        init.set_headers(&headers);
        init.set_body(&js_sys::JSON::stringify(&json_to_js(body)?)?.into());
    }
    let response = fetch(url, &init).await?;
    response_value(response).await
}

async fn fetch(url: &str, init: &web_sys::RequestInit) -> Result<web_sys::Response, JsValue> {
    let window = web_sys::window().ok_or_else(|| js_error("browser window is unavailable"))?;
    JsFuture::from(window.fetch_with_str_and_init(url, init)).await?.dyn_into()
}

async fn response_value(response: web_sys::Response) -> Result<Value, JsValue> {
    if !response.ok() {
        let status = response.status();
        let text = JsFuture::from(response.text()?).await?.as_string().unwrap_or_default();
        let message =
            serde_json::from_str::<Value>(&text).ok().and_then(|value| value.get("error").and_then(Value::as_str).map(str::to_string)).unwrap_or(text);
        return Err(js_error(&format!("cloud service returned HTTP {status}: {message}")));
    }
    let text = JsFuture::from(response.text()?).await?.as_string().ok_or_else(|| js_error("cloud response was not text"))?;
    serde_json::from_str(&text).map_err(|error| js_error(&format!("invalid cloud response JSON: {error}")))
}

fn base_url() -> String {
    crate::cloud::base_url()
}

fn set_fn(object: &js_sys::Object, name: &str, function: JsValue) -> Result<(), JsValue> {
    js_sys::Reflect::set(object, &name.into(), &function).map(|_| ())
}

fn js_to_json(value: &JsValue) -> Result<Value, JsValue> {
    if value.is_null() || value.is_undefined() {
        return Ok(json!({}));
    }
    let encoded = js_sys::JSON::stringify(value)?.as_string().ok_or_else(|| js_error("options must be JSON serializable"))?;
    serde_json::from_str(&encoded).map_err(|error| js_error(&format!("invalid options JSON: {error}")))
}

fn json_to_js(value: &Value) -> Result<JsValue, JsValue> {
    let encoded = serde_json::to_string(value).map_err(|error| js_error(&format!("serialize cloud result: {error}")))?;
    js_sys::JSON::parse(&encoded)
}

fn js_error(message: &str) -> JsValue {
    js_sys::Error::new(message).into()
}

/// A `JsValue` error as the message a person can read (the Error's text, or its debug form).
fn js_error_text(error: &JsValue) -> String {
    error.dyn_ref::<js_sys::Error>().map(|error| error.to_string().as_string().unwrap_or_default()).unwrap_or_else(|| format!("{error:?}"))
}

const RENDER_PATH: &str = "/api/v1/render";
const CAPABILITIES_PATH: &str = "/api/v1/capabilities";
