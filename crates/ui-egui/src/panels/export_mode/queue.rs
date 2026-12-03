use super::{Align2, CUSTOM, Color32, FilmcraftApp, Rect, Reg, Tokens, Value, json, pos2, vec2};

// ---------------------------------------------------------------------------------------------
// left: destinations + queue
// ---------------------------------------------------------------------------------------------

pub(super) fn queue_column(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let mut reg = Reg::default();
    let p = ui.painter();
    p.text(rect.min + vec2(14.0, 20.0), Align2::LEFT_CENTER, tl!("Destinations"), Tokens::semibold(13.0), t.text);
    let mf = Rect::from_min_size(rect.min + vec2(8.0, 38.0), vec2(rect.width() - 16.0, 26.0));
    p.rect_filled(mf, 4.0, t.row_selected);
    p.text(pos2(mf.min.x + 10.0, mf.center().y), Align2::LEFT_CENTER, tl!("Media File"), Tokens::ui(12.5), t.text);
    reg.add("export.destination.mediaFile", mf, "Media File");
    let qtop = mf.max.y + 18.0;
    let cloud_jobs: Vec<Value> = app.ui.export.cloud_jobs.as_array().cloned().unwrap_or_default();
    let n = app.session.export_queue.items.len() + cloud_jobs.len();
    p.text(pos2(rect.min.x + 14.0, qtop), Align2::LEFT_CENTER, tlf!("Queue ({n})", n), Tokens::semibold(13.0), t.text);
    // The cloud queue, when the host has one: Send to Queue then renders on the cloud host, whose
    // encoders (H.265, a GPU) the browser does not have.
    let has_cloud = app.hooks.cloud_render.is_some();
    let mut cloud_ready = false;
    if has_cloud {
        cloud_ready = app.cloud_render_request(crate::CloudRenderRequest::Capabilities).is_ok_and(|caps| caps["render"] == true);
    }
    let mut cloud_action: Option<crate::CloudRenderRequest> = None;
    if has_cloud {
        let checkbox = Rect::from_min_size(pos2(rect.max.x - 150.0, qtop - 11.0), vec2(142.0, 22.0));
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(checkbox).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let response = row.add_enabled(cloud_ready, egui::Checkbox::new(&mut app.ui.export.cloud_render, tl!("Cloud rendering")));
        reg.add("export.cloudRender", response.rect, "Cloud rendering");
        if !cloud_ready {
            response.on_hover_text(tl!("The cloud workspace service is not available; start it on the render host"));
        } else {
            response.on_hover_text(tl!("Render on the cloud host instead of this device: H.265 and GPU rendering become available"));
        }
    }
    let body = Rect::from_min_max(pos2(rect.min.x + 8.0, qtop + 14.0), pos2(rect.max.x - 8.0, rect.max.y - 40.0));
    let items: Vec<Value> = app.session.execute("export.queue.list", json!({})).ok().and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
    let now = app.now();
    let encoding: std::collections::HashMap<u64, String> = items
        .iter()
        .filter(|it| it["status"] == "encoding")
        .map(|it| {
            let id = it["id"].as_u64().unwrap_or(0);
            let text = app.steady_texts.get(&format!("queue.{id}"), now, || {
                tlf!("Encoding {n}%", n = format!("{:.0}", it["progress"].as_f64().unwrap_or(0.0) * 100.0)) + &crate::panels::eta_suffix(it)
            });
            (id, text)
        })
        .collect();
    let mut action: Option<(&'static str, Value)> = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("export-queue"));
    egui::ScrollArea::vertical().id_salt("export-queue-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        if items.is_empty() {
            ui.label(egui::RichText::new(tl!("Send exports here with Send to Queue, then start the queue.")).color(t.text_dim).size(11.5));
        }
        for (i, it) in items.iter().enumerate() {
            let id = it["id"].as_u64().unwrap_or(0);
            let status = it["status"].as_str().unwrap_or("");
            let frame = egui::Frame::NONE.fill(if i % 2 == 0 { t.row_alt } else { Color32::TRANSPARENT }).inner_margin(egui::Margin::same(6));
            let r = frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let file = std::path::Path::new(it["path"].as_str().unwrap_or("")).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                    ui.label(egui::RichText::new(format!("{} → {file}", it["sequenceName"].as_str().unwrap_or(""))).size(12.0).color(t.text));
                    let preset = it["preset"].as_str().filter(|s| !s.is_empty()).unwrap_or(CUSTOM);
                    let (label, col) = match status {
                        "ready" => (tl!("Ready").to_string(), t.text_dim),
                        "encoding" => (encoding.get(&id).cloned().unwrap_or_default(), t.accent),
                        "done" => (tl!("Done").to_string(), t.render_green),
                        "failed" => (tlf!("Failed: {e}", e = it["error"].as_str().unwrap_or("")), t.danger),
                        _ => (tl!("Cancelled").to_string(), t.text_faint),
                    };
                    if status == "encoding" {
                        // the progress and the time left on a line of their own: the column is narrow, and a wrapped "· 15 s left" reads badly
                        ui.label(egui::RichText::new(crate::i18n::t(preset)).size(11.0).color(t.text_dim));
                        // once a second, with digits of one width, so the time left doesn't shuffle the line
                        crate::widgets::tabular_label(ui, &label, &Tokens::ui(11.0), col);
                    } else {
                        ui.label(egui::RichText::new(format!("{} · {label}", crate::i18n::t(preset))).size(11.0).color(col));
                    }
                    if status == "encoding" {
                        ui.add(egui::ProgressBar::new(it["progress"].as_f64().unwrap_or(0.0) as f32).desired_height(6.0));
                    }
                    ui.horizontal(|ui| {
                        let mut b = |ui: &mut egui::Ui, key: &'static str, text: &str, enabled: bool, cmd: &'static str, params: Value| {
                            let r = ui.add_enabled(enabled, egui::Button::new(egui::RichText::new(text).size(11.0)).small());
                            reg.add(format!("export.queue.item.{id}.{key}"), r.rect, text);
                            if r.clicked() {
                                action = Some((cmd, params));
                            }
                        };
                        b(ui, "up", "Up", i > 0 && status != "encoding", "export.queue.move", json!({"id": id, "by": -1}));
                        b(ui, "down", "Down", i + 1 < items.len(), "export.queue.move", json!({"id": id, "by": 1}));
                        if matches!(status, "ready" | "encoding") {
                            b(ui, "cancel", "Cancel", true, "export.queue.cancel", json!({"id": id}));
                        } else {
                            b(ui, "retry", "Retry", true, "export.queue.retry", json!({"id": id, "start": true}));
                        }
                        b(ui, "remove", "Remove", status != "encoding", "export.queue.remove", json!({"id": id}));
                    });
                })
                .response;
            reg.add(format!("export.queue.item.{id}"), r.rect, status);
        }
        // The cloud queue's jobs: rendered on the cloud host, so the row shows its state and
        // size instead of a frame progress, and its buttons remove or download it.
        for job in &cloud_jobs {
            let id = job["id"].as_str().unwrap_or_default();
            let status = job["status"].as_str().unwrap_or("");
            let frame =
                egui::Frame::NONE.fill(if items.len().is_multiple_of(2) { t.row_alt } else { Color32::TRANSPARENT }).inner_margin(egui::Margin::same(6));
            let r = frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(format!("{} · {}", job["name"].as_str().unwrap_or("Render"), tl!("Cloud"))).size(12.0).color(t.text));
                    let (label, col) = match status {
                        "queued" => (tl!("Queued").to_string(), t.text_dim),
                        "running" => (tlf!("Rendering {mib} MiB", mib = format!("{:.1}", job["bytes"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0))), t.accent),
                        "done" => (tl!("Done").to_string(), t.render_green),
                        "failed" => (tlf!("Failed: {e}", e = job["error"].as_str().unwrap_or("")), t.danger),
                        _ => (tl!("Cancelled").to_string(), t.text_faint),
                    };
                    ui.label(egui::RichText::new(format!("{} · {}", crate::i18n::t(job["format"].as_str().unwrap_or("h264")), label)).size(11.0).color(col));
                    ui.horizontal(|ui| {
                        if status == "done" {
                            let b = ui.add(egui::Button::new(egui::RichText::new(tl!("Download")).size(11.0)).small());
                            reg.add(format!("export.queue.cloud.{id}.download"), b.rect, "Download");
                            if b.clicked() {
                                cloud_action = Some(crate::CloudRenderRequest::Download { id: id.to_string() });
                            }
                        }
                        let b = ui.add_enabled(status != "running", egui::Button::new(egui::RichText::new(tl!("Remove")).size(11.0)).small());
                        reg.add(format!("export.queue.cloud.{id}.remove"), b.rect, "Remove");
                        if b.clicked() {
                            cloud_action = Some(crate::CloudRenderRequest::Remove { id: id.to_string() });
                        }
                        if status == "running" {
                            let b = ui.add(egui::Button::new(egui::RichText::new(tl!("Cancel")).size(11.0)).small());
                            reg.add(format!("export.queue.cloud.{id}.cancel"), b.rect, "Cancel");
                            if b.clicked() {
                                cloud_action = Some(crate::CloudRenderRequest::Remove { id: id.to_string() });
                            }
                        }
                    });
                })
                .response;
            reg.add(format!("export.queue.cloud.{id}"), r.rect, status);
        }
    });
    // footer
    let running = app.session.export_queue.running;
    let has_ready = items.iter().any(|i| i["status"] == "ready");
    let foot = Rect::from_min_max(pos2(rect.min.x + 8.0, rect.max.y - 34.0), pos2(rect.max.x - 8.0, rect.max.y - 6.0));
    let mut f = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let r = f.add_enabled(!running && has_ready, egui::Button::new(tl!("Start Queue")));
    reg.add("export.queue.start", r.rect, "Start Queue");
    if r.clicked() {
        action = Some(("export.queue.start", json!({})));
    }
    let r = f.add_enabled(running, egui::Button::new(tl!("Stop")));
    reg.add("export.queue.stop", r.rect, "Stop");
    if r.clicked() {
        action = Some(("export.queue.stop", json!({})));
    }
    let r =
        f.add_enabled(items.iter().any(|i| matches!(i["status"].as_str(), Some("done" | "failed" | "cancelled"))), egui::Button::new(tl!("Clear Finished")));
    reg.add("export.queue.clear", r.rect, "Clear Finished");
    if r.clicked() {
        action = Some(("export.queue.clear", json!({})));
    }
    reg.flush(app);
    if let Some((cmd, p)) = action
        && let Err(e) = app.session.execute(cmd, p)
    {
        app.ui.status = e.to_string();
    }
    if let Some(request) = cloud_action
        && let Err(e) = app.cloud_render_request(request)
    {
        app.ui.status = e;
    }
}
