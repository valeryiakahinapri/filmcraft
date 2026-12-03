//! The cloud render queue: the workspace service runs FilmCraft's own CLI on the machine it runs
//! on, so a browser — which has no H.265 encoder and no GPU compositor — renders through it.
//!
//! A job is the project as the browser sent it, with every media path the browser's virtual file
//! system named rewritten to the stored asset file it came from, plus the export settings and the
//! output file. The queue runs one job at a time, reports its state through the list and an SSE
//! stream of status events, and offers the finished file with HTTP `Range` support.
//!
//! Nothing here trusts the browser: the project and settings are size-capped, the media map only
//! resolves ids the workspace already stores, the format chooses one of the single-file outputs
//! (an image sequence has no one file to hand back), and the CLI runs in the job's own directory
//! with its own data directory, so a render never reads or writes the service's presets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as RoutePath, State};
use axum::http::header::{ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_NONE_MATCH, RANGE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::process::Command;
use tokio::sync::{Mutex, OnceCell, Semaphore};
use tokio_util::io::ReaderStream;

use crate::{ApiError, AppState, AssetRecord, hex_digest, mime_type, parse_range, safe_header_filename, variant_path};

/// A render job's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub(crate) fn terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// One render job, as the list and the status events report it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderJob {
    pub id: String,
    pub name: String,
    pub status: JobStatus,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
    /// Bytes of the output file so far (the finished size once done).
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub format: String,
    /// The output file's name, for the download's `Content-Disposition`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

/// What the browser submits: the project document, the export settings, a display name and the
/// media map — every virtual path the project names, by the cloud asset it came from.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderRequest {
    pub project: String,
    #[serde(default)]
    pub media: BTreeMap<String, String>,
    pub settings: Value,
    #[serde(default)]
    pub name: String,
}

/// The queue and everything a job needs.
pub struct RenderState {
    root: PathBuf,
    assets: Arc<Mutex<BTreeMap<String, AssetRecord>>>,
    jobs: Arc<Mutex<Vec<RenderJob>>>,
    slot: Arc<Semaphore>,
    cli: Option<PathBuf>,
    capabilities: OnceCell<Value>,
}

impl RenderState {
    /// Open the queue under `root`, resolving the CLI once. Jobs a previous process left running
    /// are marked failed: their process died with it.
    pub async fn open(root: PathBuf, assets: Arc<Mutex<BTreeMap<String, AssetRecord>>>) -> Self {
        let cli = std::env::var_os("FILMCRAFT_CLI").map(PathBuf::from).filter(|path| path.is_file()).or_else(find_cli);
        Self::open_with(root, assets, cli).await
    }

    /// [`Self::open`] with the CLI named by the caller (the tests' fake CLI).
    pub async fn open_with(root: PathBuf, assets: Arc<Mutex<BTreeMap<String, AssetRecord>>>, cli: Option<PathBuf>) -> Self {
        let mut jobs = Vec::new();
        if let Ok(mut entries) = tokio::fs::read_dir(root.join("renders")).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let Ok(bytes) = tokio::fs::read(entry.path().join("job.json")).await else { continue };
                let Ok(mut job) = serde_json::from_slice::<RenderJob>(&bytes) else { continue };
                if matches!(job.status, JobStatus::Queued | JobStatus::Running) {
                    job.status = JobStatus::Failed;
                    job.error = Some("interrupted by a restart of the cloud service".into());
                    job.finished_at = Some(now_ms());
                    let _ = write_job(&entry.path(), &job).await;
                }
                jobs.push(job);
            }
        }
        jobs.sort_by_key(|job| job.created_at);
        Self { root, assets, jobs: Arc::new(Mutex::new(jobs)), slot: Arc::new(Semaphore::new(1)), cli, capabilities: OnceCell::new() }
    }

    fn job_dir(&self, id: &str) -> PathBuf {
        self.root.join("renders").join(id)
    }

    /// The encoders the CLI reports, asked once per process.
    pub async fn capabilities(&self) -> Value {
        if let Some(value) = self.capabilities.get() {
            return value.clone();
        }
        let value = self.probe_capabilities().await;
        let _ = self.capabilities.set(value.clone());
        value
    }

    async fn probe_capabilities(&self) -> Value {
        let Some(cli) = &self.cli else {
            return json!({"render": false, "reason": "filmcraft-cli was not found; set FILMCRAFT_CLI to its path on the cloud host"});
        };
        match Command::new(cli).arg("encoders").kill_on_drop(true).output().await {
            Ok(output) if output.status.success() => {
                let parsed = serde_json::from_slice::<Value>(&output.stdout).unwrap_or_else(|_| json!({}));
                json!({"render": true, "cli": cli, "encoders": parsed["encoders"], "hevcHdr": parsed["hevcHdr"], "hardwareDecoders": parsed["hardwareDecoders"]})
            }
            Ok(output) => json!({
                "render": false,
                "reason": format!("filmcraft-cli encoders exited with {}: {}", output.status, String::from_utf8_lossy(&output.stderr).trim())
            }),
            Err(error) => json!({"render": false, "reason": format!("filmcraft-cli could not start: {error}")}),
        }
    }

    /// Queue a render: rewrite the media paths, write the job's project and settings, and start
    /// the run when the queue's slot is free.
    pub async fn submit(&self, request: RenderRequest) -> Result<RenderJob, ApiError> {
        if request.project.len() as u64 > MAX_PROJECT_BYTES {
            return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "the project exceeds the 16 MiB render limit"));
        }
        if request.settings.to_string().len() as u64 > MAX_SETTINGS_BYTES {
            return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "the export settings exceed the 1 MiB render limit"));
        }
        let capabilities = self.capabilities().await;
        if capabilities["render"] != true {
            return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "cloud rendering is unavailable on this host"));
        }
        let format = request.settings["format"].as_str().unwrap_or("h264").to_ascii_lowercase();
        let extension = output_extension(&format).ok_or_else(|| {
            ApiError::new(StatusCode::BAD_REQUEST, "this format produces no single file to download (an image sequence); choose a video or audio format")
        })?;
        let name = safe_name(&request.name).unwrap_or_else(|| "Render".to_string());
        // The project document, with every media path the browser named replaced by the stored
        // asset file: the CLI opens real paths.
        let mut project: Value = serde_json::from_str(&request.project).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "the project is not valid JSON"))?;
        let assets = self.assets.lock().await;
        let mut media = BTreeMap::new();
        for (path, id) in &request.media {
            let asset = assets.get(id).ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "the media map names an asset the workspace does not have"))?;
            let file = variant_path(&self.root, id, "source", &asset.source.etag);
            if !file.is_file() {
                return Err(ApiError::new(StatusCode::CONFLICT, "a media asset's file is missing from the workspace"));
            }
            media.insert(path.clone(), file);
        }
        drop(assets);
        rewrite_paths(&mut project, &media);
        let id = new_job_id();
        let dir = self.job_dir(&id);
        tokio::fs::create_dir_all(dir.join("data")).await.map_err(ApiError::internal)?;
        let project_path = dir.join("project.fcproj");
        tokio::fs::write(&project_path, serde_json::to_vec(&project).map_err(ApiError::internal)?).await.map_err(ApiError::internal)?;
        let settings_path = dir.join("settings.json");
        tokio::fs::write(&settings_path, request.settings.to_string()).await.map_err(ApiError::internal)?;
        let output = dir.join(format!("out.{extension}"));
        let job = RenderJob {
            id: id.clone(),
            name: name.clone(),
            status: JobStatus::Queued,
            created_at: now_ms(),
            started_at: None,
            finished_at: None,
            bytes: 0,
            error: None,
            format,
            output: Some(format!("{name}.{extension}")),
        };
        write_job(&dir, &job).await;
        self.jobs.lock().await.push(job.clone());
        let queue = Arc::new(Queue { root: self.root.clone(), jobs: self.jobs.clone(), slot: self.slot.clone(), cli: self.cli.clone() });
        tokio::spawn(run(queue, job.clone(), project_path, settings_path, output));
        Ok(job)
    }

    pub async fn list(&self) -> Vec<RenderJob> {
        self.jobs.lock().await.clone()
    }

    pub async fn get(&self, id: &str) -> Option<RenderJob> {
        self.jobs.lock().await.iter().find(|job| job.id == id).cloned()
    }

    /// Cancel a job: a queued one is dropped, a running one's process is killed, and the job's
    /// files go with it.
    pub async fn cancel(&self, id: &str) -> Result<RenderJob, ApiError> {
        let mut jobs = self.jobs.lock().await;
        let job = jobs.iter_mut().find(|job| job.id == id).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "render job not found"))?;
        if job.status.terminal() {
            return Ok(job.clone());
        }
        job.status = JobStatus::Cancelled;
        job.finished_at = Some(now_ms());
        let cancelled = job.clone();
        drop(jobs);
        let _ = tokio::fs::remove_dir_all(self.job_dir(id)).await;
        Ok(cancelled)
    }

    /// Remove a finished job and its files.
    pub async fn remove(&self, id: &str) -> Result<(), ApiError> {
        let mut jobs = self.jobs.lock().await;
        let index = jobs.iter().position(|job| job.id == id).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "render job not found"))?;
        if !jobs[index].status.terminal() {
            return Err(ApiError::new(StatusCode::CONFLICT, "cancel the render before removing it"));
        }
        jobs.remove(index);
        drop(jobs);
        let _ = tokio::fs::remove_dir_all(self.job_dir(id)).await;
        Ok(())
    }

    /// The finished file's path, size and download name.
    pub async fn output(&self, id: &str) -> Result<(PathBuf, u64, String), ApiError> {
        let job = self.get(id).await.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "render job not found"))?;
        if job.status != JobStatus::Done {
            return Err(ApiError::new(StatusCode::NOT_FOUND, "the render has no finished file"));
        }
        let extension = output_extension(&job.format).unwrap_or("mp4");
        let path = self.job_dir(id).join(format!("out.{extension}"));
        let size = tokio::fs::metadata(&path).await.map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "the render's file is missing"))?.len();
        Ok((path, size, job.output.unwrap_or_else(|| format!("{id}.{extension}"))))
    }
}

/// The parts of the queue one run task needs.
struct Queue {
    root: PathBuf,
    jobs: Arc<Mutex<Vec<RenderJob>>>,
    slot: Arc<Semaphore>,
    cli: Option<PathBuf>,
}

impl Queue {
    async fn update(&self, id: &str, change: impl FnOnce(&mut RenderJob)) -> RenderJob {
        let mut jobs = self.jobs.lock().await;
        let job = jobs.iter_mut().find(|job| job.id == id);
        let updated = match job {
            Some(job) => {
                change(job);
                job.clone()
            }
            None => RenderJob {
                id: id.to_string(),
                name: String::new(),
                status: JobStatus::Failed,
                created_at: 0,
                started_at: None,
                finished_at: None,
                bytes: 0,
                error: Some("the job was cancelled".into()),
                format: String::new(),
                output: None,
            },
        };
        drop(jobs);
        let dir = self.root.join("renders").join(id);
        let _ = write_job(&dir, &updated).await;
        updated
    }
}

async fn run(queue: Arc<Queue>, job: RenderJob, project: PathBuf, settings: PathBuf, output: PathBuf) {
    let _permit = match queue.slot.clone().acquire_owned().await {
        Ok(permit) => permit,
        Err(_) => return,
    };
    // A cancelled queued job never starts.
    if queue.jobs.lock().await.iter().any(|other| other.id == job.id && other.status == JobStatus::Cancelled) {
        return;
    }
    queue
        .update(&job.id, |job| {
            job.status = JobStatus::Running;
            job.started_at = Some(now_ms());
        })
        .await;
    let Some(cli) = queue.cli.clone() else {
        queue
            .update(&job.id, |job| {
                job.status = JobStatus::Failed;
                job.error = Some("filmcraft-cli is not available on the cloud host".into());
                job.finished_at = Some(now_ms());
            })
            .await;
        return;
    };
    let settings = tokio::fs::read_to_string(&settings).await.unwrap_or_default();
    let dir = project.parent().map(Path::to_path_buf).unwrap_or_else(|| queue.root.clone());
    // The CLI's diagnostics go to a log file (a pipe would need a reader for every byte it
    // writes); the result is the exit status and the output file.
    let log = tokio::fs::OpenOptions::new().create(true).write(true).truncate(true).open(dir.join("render.log")).await;
    let mut command = Command::new(&cli);
    command
        .arg("--project")
        .arg(&project)
        .arg("--data-dir")
        .arg(dir.join("data"))
        .arg("export")
        .arg(&output)
        .arg("--format")
        .arg(&job.format)
        .arg("--settings")
        .arg(settings)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .kill_on_drop(true);
    if let Ok(log) = log {
        command.stderr(log.into_std().await);
    }
    let spawned = command.spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            let message = format!("filmcraft-cli could not start: {error}");
            queue
                .update(&job.id, |job| {
                    job.status = JobStatus::Failed;
                    job.finished_at = Some(now_ms());
                    job.error = Some(message);
                })
                .await;
            return;
        }
    };
    // Wait while watching for a cancel: the run owns the child, and a cancel is the job's record
    // saying so (the DELETE handler cannot reach this process handle).
    let mut cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(error) => {
                let message = format!("filmcraft-cli could not be waited on: {error}");
                queue
                    .update(&job.id, |job| {
                        job.status = JobStatus::Failed;
                        job.finished_at = Some(now_ms());
                        job.error = Some(message);
                    })
                    .await;
                return;
            }
        }
        let gone = queue.jobs.lock().await.iter().any(|other| other.id == job.id && other.status == JobStatus::Cancelled);
        if gone {
            cancelled = true;
            let _ = child.kill().await;
            break None;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    if cancelled {
        return;
    }
    let log_tail = tokio::fs::read_to_string(dir.join("render.log")).await.map(|text| tail(&text)).unwrap_or_default();
    match status {
        Some(status) if status.success() => {
            let bytes = tokio::fs::metadata(&output).await.map(|meta| meta.len()).unwrap_or(0);
            queue
                .update(&job.id, |job| {
                    job.status = JobStatus::Done;
                    job.finished_at = Some(now_ms());
                    job.bytes = bytes;
                })
                .await;
        }
        Some(status) => {
            let message = format!("filmcraft-cli exited with {status}: {log_tail}");
            queue
                .update(&job.id, |job| {
                    job.status = JobStatus::Failed;
                    job.finished_at = Some(now_ms());
                    job.error = Some(message);
                })
                .await;
        }
        None => {}
    }
}

fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    lines.iter().rev().take(6).rev().copied().collect::<Vec<_>>().join(" | ")
}

async fn write_job(dir: &Path, job: &RenderJob) {
    let Ok(bytes) = serde_json::to_vec(job) else { return };
    let temp = dir.join("job.json.tmp");
    if tokio::fs::write(&temp, bytes).await.is_ok() {
        let _ = tokio::fs::rename(&temp, dir.join("job.json")).await;
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn new_job_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut digest = Sha256::new();
    digest.update(now_ms().to_le_bytes());
    digest.update(n.to_le_bytes());
    digest.update(std::process::id().to_le_bytes());
    format!("r{}", &hex_digest(&digest.finalize())[..16])
}

fn safe_name(name: &str) -> Option<String> {
    let clean: String = name.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\') { '_' } else { c }).collect();
    let clean = clean.trim();
    (!clean.is_empty() && clean.len() <= 120).then(|| clean.to_string())
}

/// The single file a format produces, or `None` for an image sequence (no one file to hand back).
fn output_extension(format: &str) -> Option<&'static str> {
    Some(match format {
        "h264" | "hevc" | "av1" => "mp4",
        "prores" | "dnxhr" | "apv" | "mjpeg" => "mov",
        "mxf-op1a" | "mxf-opatom" => "mxf",
        "wav" => "wav",
        "aiff" => "aif",
        "aac" => "m4a",
        "mp3" => "mp3",
        "flac" => "flac",
        _ => return None,
    })
}

/// Replace every string in `project` that names a mapped media path with the stored file's path.
fn rewrite_paths(project: &mut Value, media: &BTreeMap<String, PathBuf>) {
    match project {
        Value::String(text) => {
            if let Some(file) = media.get(text.as_str()) {
                *text = file.to_string_lossy().into_owned();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| rewrite_paths(item, media)),
        Value::Object(map) => map.values_mut().for_each(|item| rewrite_paths(item, media)),
        _ => {}
    }
}

/// Find `filmcraft-cli` on `PATH`.
fn find_cli() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join("filmcraft-cli")).find(|candidate| candidate.is_file())
}

const MAX_PROJECT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

// ---------------------------------------------------------------------------
// HTTP handlers
// ---------------------------------------------------------------------------

pub async fn capabilities(State(state): State<AppState>) -> Json<Value> {
    Json(state.render.capabilities().await)
}

pub async fn list(State(state): State<AppState>) -> Json<Vec<RenderJob>> {
    Json(state.render.list().await)
}

pub async fn submit(State(state): State<AppState>, Json(request): Json<RenderRequest>) -> Result<(StatusCode, Json<RenderJob>), ApiError> {
    let job = state.render.submit(request).await?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

pub async fn get(State(state): State<AppState>, RoutePath(id): RoutePath<String>) -> Result<Json<RenderJob>, ApiError> {
    state.render.get(&id).await.map(Json).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "render job not found"))
}

pub async fn cancel(State(state): State<AppState>, RoutePath(id): RoutePath<String>) -> Result<Json<RenderJob>, ApiError> {
    state.render.cancel(&id).await.map(Json)
}

pub async fn remove(State(state): State<AppState>, RoutePath(id): RoutePath<String>) -> Result<StatusCode, ApiError> {
    state.render.remove(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A server-sent stream of the job's status: one `status` event whenever the record changes, a
/// comment every 15 s to keep the connection open, and the stream ends once the job is terminal.
pub async fn events(State(state): State<AppState>, RoutePath(id): RoutePath<String>) -> Result<Response, ApiError> {
    if state.render.get(&id).await.is_none() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "render job not found"));
    }
    let stream = futures_util::stream::unfold((state, id, String::new(), 0u32, false), |(state, id, mut last, mut tick, mut ended)| async move {
        loop {
            if ended {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
            let job = state.render.get(&id).await?;
            let encoded = serde_json::to_string(&job).unwrap_or_default();
            tick = tick.wrapping_add(1);
            if encoded != last {
                last = encoded;
                ended = job.status.terminal();
                return Some((Ok::<_, std::convert::Infallible>(Event::default().event("status").data(last.clone())), (state, id, last, tick, ended)));
            }
            if job.status.terminal() {
                ended = true;
                continue;
            }
            if tick % 30 == 0 {
                return Some((Ok(Event::default().comment("ping")), (state, id, last, tick, ended)));
            }
        }
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))).into_response())
}

/// The finished file, with the same `Range` support as the asset downloads.
pub async fn file(State(state): State<AppState>, RoutePath(id): RoutePath<String>, headers: HeaderMap) -> Result<Response, ApiError> {
    let (path, size, name) = state.render.output(&id).await?;
    let etag = format!("\"{}-{size}\"", safe_header_filename(&id));
    let mut response_headers = HeaderMap::new();
    response_headers.insert(ETAG, HeaderValue::from_str(&etag).map_err(ApiError::internal)?);
    response_headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    response_headers.insert(CONTENT_TYPE, HeaderValue::from_str(mime_type(&name)).map_err(ApiError::internal)?);
    if headers
        .get(IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').map(str::trim).any(|tag| tag == "*" || tag == etag))
    {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        *response.headers_mut() = response_headers;
        return Ok(response);
    }
    let range = match headers.get(RANGE).and_then(|value| value.to_str().ok()) {
        Some(value) => match parse_range(value, size) {
            Some(range) => Some(range),
            None => {
                let mut response = (StatusCode::RANGE_NOT_SATISFIABLE, Json(json!({"error": "requested byte range is invalid"}))).into_response();
                response.headers_mut().insert(CONTENT_RANGE, HeaderValue::from_str(&format!("bytes */{size}")).map_err(ApiError::internal)?);
                return Ok(response);
            }
        },
        None => None,
    };
    let (start, length, status) = match range {
        Some((start, end)) => (start, end - start + 1, StatusCode::PARTIAL_CONTENT),
        None => (0, size, StatusCode::OK),
    };
    let mut file = tokio::fs::File::open(&path).await.map_err(ApiError::internal)?;
    if start > 0 {
        file.seek(tokio::io::SeekFrom::Start(start)).await.map_err(ApiError::internal)?;
    }
    let body = Body::from_stream(ReaderStream::new(file.take(length)));
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().extend(response_headers);
    response.headers_mut().insert(CONTENT_LENGTH, HeaderValue::from_str(&length.to_string()).map_err(ApiError::internal)?);
    if let Some((start, end)) = range {
        response.headers_mut().insert(CONTENT_RANGE, HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")).map_err(ApiError::internal)?);
    }
    let filename = safe_header_filename(&name);
    response.headers_mut().insert(CONTENT_DISPOSITION, HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")).map_err(ApiError::internal)?);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_paths_are_rewritten_to_the_stored_files() {
        let mut project = json!({
            "items": [{"path": "/files/clip one.mp4"}, {"path": "/files/other.mp4"}],
            "name": "/files/clip one.mp4"
        });
        let media = BTreeMap::from([("/files/clip one.mp4".to_string(), PathBuf::from("/data/a.mp4"))]);
        rewrite_paths(&mut project, &media);
        assert_eq!(project["items"][0]["path"], "/data/a.mp4", "a mapped path becomes the stored file");
        assert_eq!(project["items"][1]["path"], "/files/other.mp4", "an unmapped path is kept");
        assert_eq!(project["name"], "/data/a.mp4", "any string is rewritten, wherever it sits");
    }

    #[test]
    fn only_single_file_formats_have_an_output() {
        assert_eq!(output_extension("h264"), Some("mp4"));
        assert_eq!(output_extension("hevc"), Some("mp4"));
        assert_eq!(output_extension("prores"), Some("mov"));
        assert_eq!(output_extension("mxf-op1a"), Some("mxf"));
        assert_eq!(output_extension("png"), None, "an image sequence has no one file");
        assert_eq!(output_extension("gif"), None);
    }

    #[test]
    fn job_names_lose_path_separators_and_controls() {
        assert_eq!(safe_name("Episode 01").as_deref(), Some("Episode 01"));
        assert_eq!(safe_name("../../etc/passwd").as_deref(), Some(".._.._etc_passwd"));
        assert_eq!(safe_name("   "), None);
        assert_eq!(safe_name("a\u{0007}b").as_deref(), Some("a_b"));
    }
}
