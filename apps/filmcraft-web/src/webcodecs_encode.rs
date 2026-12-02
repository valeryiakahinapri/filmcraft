//! WebCodecs H.264 video *encoding* for exports in the browser: the browser's encoder — hardware
//! when the platform has one — behind the engine's [`VideoEncoder`] trait, with FilmCraft's own
//! software encoder as the fallback it already is.
//!
//! WebCodecs encodes asynchronously, and the export's [`VideoEncoder`] trait is synchronous, so
//! this follows the decode path's pattern ([`crate::webcodecs`]) at the export's pace:
//!
//! - [`encode`] hands the rendered RGBA picture to the browser as a `VideoFrame` and returns the
//!   packets of *earlier* frames that the encoder's output callback has delivered between the
//!   export steps. The software encoder works the same way — B-frame reordering holds pictures
//!   back and the packets of a frame come with a later call — so the pipeline was built for
//!   exactly this lag, and the muxer only ever sees a well-ordered packet stream.
//! - [`flush`] drains what has arrived, asks the browser encoder to flush, and — while frames are
//!   still in flight — marks [`filmcraft_media::pending`] like a Blob read that is still loading,
//!   so the export step retries on a later pump. The one-frame lag at the very end is the only
//!   place the encoder asks to wait.
//! - The `avcC` sample entry comes from the first output chunk's `decoderConfig.description`,
//!   which is why the muxer is only opened at the first interleave cut, 16 frames in — long after
//!   the first chunk has arrived.
//! - The encoder takes an export only when it was *verified* at start-up
//!   (`VideoEncoder.isConfigSupported` for the profile and up to a proven resolution) and the
//!   settings are single-pass, 8-bit SDR, MP4/MOV. Everything else — two-pass, High 10, HDR, MXF —
//!   is declined with a reason, and the software encoder runs with the report saying why.
//! - Any encoder error or stall fails the export with a clear message instead of writing a broken
//!   file; retrying with hardware encoding off uses the software encoder.
//!
//! `?nowebcodecs` disables this together with the decode path. Support shows up in
//! `filmcraft.info().webcodecsEncode`; the export report names the encoder "WebCodecs".
//!
//! [`VideoEncoder`]: filmcraft_engine::export::VideoEncoder
//! [`encode`]: VideoEncoder::encode
//! [`flush`]: VideoEncoder::flush

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use filmcraft_engine::export::{
    BitrateMode, ColorSignal, EncodedPacket, EncoderFrame, ExportError, ExportSettings, Format, H264Pass, H264Profile, HardwareEncoding, VideoEncoder,
    note_hw_encode_declined_by,
};
use filmcraft_isobmff::{AvcConfig, SampleEntry};
use filmcraft_media::pending;
use filmcraft_time::FrameRate;
use serde_json::json;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;

/// The browser encoder may hold a few frames (reordering, rate control); past this many in flight
/// it is wedged, not busy, and the export must fail rather than queue forever.
const MAX_IN_FLIGHT: u64 = 32;
/// No output at all this long after the first submit: the encoder is stalled (a healthy one emits
/// the first keyframe within milliseconds) and the export fails with a clear message.
const FIRST_OUTPUT_TIMEOUT_MS: f64 = 2000.0;
/// No output progress this long during the flush wait: same verdict.
const FLUSH_TIMEOUT_MS: f64 = 5000.0;

type FactoryResult = std::result::Result<Box<dyn VideoEncoder>, ExportError>;

fn get(o: &JsValue, k: &str) -> JsValue {
    js_sys::Reflect::get(o, &k.into()).unwrap_or(JsValue::UNDEFINED)
}

fn call(o: &JsValue, method: &str, args: &[&JsValue]) -> Result<JsValue, JsValue> {
    let f: js_sys::Function = get(o, method).dyn_into()?;
    let a = js_sys::Array::new();
    for x in args {
        a.push(x);
    }
    f.apply(o, &a)
}

fn ctor(name: &str) -> Option<js_sys::Function> {
    get(&js_sys::global(), name).dyn_into().ok()
}

fn obj(pairs: &[(&str, JsValue)]) -> JsValue {
    let o = js_sys::Object::new();
    for (k, v) in pairs {
        let _ = js_sys::Reflect::set(&o, &(*k).into(), v);
    }
    o.into()
}

fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// The export error the trait's `Result` wants.
fn enc_err(msg: impl Into<String>) -> ExportError {
    ExportError::Encode(msg.into())
}

/// One encoded access unit as the browser's output callback delivered it.
struct OutChunk {
    pts_us: i64,
    key: bool,
    bytes: Vec<u8>,
}

/// A live browser `VideoEncoder` and everything its callbacks delivered. Kept in the thread-local
/// session table because JS values are not `Send` and the trait's encoder must be — on wasm there
/// is exactly one thread, the UI thread the export pumps on.
struct EncSession {
    encoder: JsValue,
    queue: Rc<RefCell<Vec<OutChunk>>>,
    description: Rc<RefCell<Option<Vec<u8>>>>,
    error: Rc<RefCell<Option<String>>>,
    /// Bumped by the output callback: the last time an encoded chunk arrived.
    progress_ms: Rc<Cell<f64>>,
    _closures: (Closure<dyn FnMut(JsValue, JsValue)>, Closure<dyn FnMut(JsValue)>),
    /// The index of the last frame handed to the browser encoder (`None` = none yet).
    submitted: Option<u64>,
    /// Chunks the output callback has delivered.
    emitted: u64,
    first_submit_ms: Option<f64>,
}

impl EncSession {
    fn take_error(&self) -> Option<String> {
        self.error.borrow_mut().take()
    }

    /// Frames submitted but not encoded yet.
    fn in_flight(&self) -> u64 {
        self.submitted.map_or(0, |last| (last + 1).saturating_sub(self.emitted))
    }

    /// Collect the arrived chunks as mux packets. Chunks come in output (decode) order; the DTS is
    /// the running sample count and the PTS the chunk's timestamp, so a reordering encoder's
    /// B-frames land with the composition offset they need.
    fn drain(&mut self, rate: FrameRate, emitted: &mut u64, first_pts: &mut Option<i64>) -> Vec<EncodedPacket> {
        let chunks: Vec<OutChunk> = std::mem::take(&mut *self.queue.borrow_mut());
        let mut out = Vec::with_capacity(chunks.len());
        for c in chunks {
            let dts = (*emitted as i64) * rate.den;
            let pts = ((c.pts_us as f64) * rate.num as f64 / 1e6).round() as i64;
            if first_pts.is_none() {
                *first_pts = Some(pts);
            }
            out.push(EncodedPacket { data: c.bytes, key: c.key, duration: rate.den as u32, composition_offset: (pts - dts) as i32 });
            *emitted += 1;
        }
        self.emitted = *emitted;
        if !out.is_empty() {
            ENCODED.with(|n| n.set(n.get().saturating_add(out.len() as u64)));
            ENCODED_BYTES.with(|b| b.set(b.get().saturating_add(out.iter().map(|p| p.data.len() as u64).sum())));
        }
        out
    }

    /// Hand one rendered RGBA picture to the browser as a `VideoFrame`.
    fn submit(&mut self, f: &EncoderFrame, rate: FrameRate, key: bool) -> Result<(), String> {
        let frame_ctor = ctor("VideoFrame").ok_or("no VideoFrame")?;
        let fps = rate.num as f64 / rate.den as f64;
        let pts_us = ((f.index as f64) * 1e6 / fps).round() as i64;
        let dur_us = (1e6 / fps).round() as i64;
        let data = js_sys::Uint8Array::from(f.rgba);
        // Straight-alpha sRGB/709, exactly what the software encoder converts from: BT.709
        // primaries and matrix, limited range — the browser encoder turns that into its 4:2:0 and
        // the sample entry's colr says 709.
        let color = obj(&[("primaries", "bt709".into()), ("transfer", "bt709".into()), ("matrix", "bt709".into()), ("fullRange", false.into())]);
        let init = obj(&[
            ("format", "RGBA".into()),
            ("codedWidth", f.width.into()),
            ("codedHeight", f.height.into()),
            // microseconds as JS numbers: an i64 would cross as a BigInt, which the constructor
            // rejects ("Cannot convert a BigInt value to a number")
            ("timestamp", (pts_us as f64).into()),
            ("duration", (dur_us as f64).into()),
            ("colorSpace", color),
            ("alpha", "discard".into()),
        ]);
        let frame = js_sys::Reflect::construct(&frame_ctor, &js_sys::Array::of2(&data.into(), &init)).map_err(|e| format!("VideoFrame: {e:?}"))?;
        let opts = obj(&[("keyFrame", key.into())]);
        let r = call(&self.encoder, "encode", &[&frame, &opts]);
        // the encoder closes the frame it took; close() on a closed frame is a no-op
        let _ = call(&frame, "close", &[]);
        r.map_err(|e| format!("encode: {e:?}"))?;
        if self.first_submit_ms.is_none() {
            self.first_submit_ms = Some(now_ms());
        }
        self.submitted = Some(f.index);
        Ok(())
    }

    /// Build a browser `VideoEncoder` configured for one export.
    fn new(codec: &str, w: u32, h: u32, fps: f64, bitrate: u32, constant: bool) -> Result<EncSession, String> {
        let ve = ctor("VideoEncoder").ok_or("no VideoEncoder")?;
        let queue: Rc<RefCell<Vec<OutChunk>>> = Rc::default();
        let description: Rc<RefCell<Option<Vec<u8>>>> = Rc::default();
        let error: Rc<RefCell<Option<String>>> = Rc::default();
        let progress_ms = Rc::new(Cell::new(now_ms()));
        let (q, desc, err, prog) = (queue.clone(), description.clone(), error.clone(), progress_ms.clone());
        let on_output = Closure::<dyn FnMut(JsValue, JsValue)>::new(move |chunk: JsValue, meta: JsValue| {
            let key = get(&chunk, "type").as_string().is_some_and(|t| t == "key");
            let pts_us = get(&chunk, "timestamp").as_f64().unwrap_or(0.0).round() as i64;
            let len = get(&chunk, "byteLength").as_f64().unwrap_or(0.0) as usize;
            let mut bytes = vec![0u8; len];
            if len > 0 {
                let view = js_sys::Uint8Array::new_with_length(len as u32);
                // copyTo fills the view; a throw means the chunk is unreadable, not the export
                if call(&chunk, "copyTo", &[&view.clone().into()]).is_ok() {
                    view.copy_to(&mut bytes);
                } else {
                    *err.borrow_mut() = Some("the encoder delivered an unreadable chunk".into());
                    return;
                }
            }
            // the avcC record of the first chunk configures the MP4 track
            if desc.borrow().is_none() {
                let dc = get(&meta, "decoderConfig");
                let d = get(&dc, "description");
                let copied = d.dyn_ref::<js_sys::ArrayBuffer>().map(|b| js_sys::Uint8Array::new(b).to_vec());
                let copied = copied.or_else(|| d.dyn_ref::<js_sys::Uint8Array>().map(|v| v.to_vec()));
                *desc.borrow_mut() = copied;
            }
            q.borrow_mut().push(OutChunk { pts_us, key, bytes });
            prog.set(now_ms());
            crate::repaint();
        });
        let e = error.clone();
        let on_error = Closure::<dyn FnMut(JsValue)>::new(move |err: JsValue| {
            log::warn!("WebCodecs encoder error: {err:?}");
            *e.borrow_mut() = Some(format!("{err:?}"));
            crate::repaint();
        });
        let init = obj(&[("output", on_output.as_ref().clone()), ("error", on_error.as_ref().clone())]);
        let encoder = js_sys::Reflect::construct(&ve, &js_sys::Array::of1(&init)).map_err(|e| format!("{e:?}"))?;
        let cfg = obj(&[
            ("codec", codec.into()),
            ("width", w.into()),
            ("height", h.into()),
            ("bitrate", bitrate.into()),
            ("framerate", fps.into()),
            ("avc", obj(&[("format", "avc".into())])),
            // the export is not realtime: quality over latency
            ("latencyMode", "quality".into()),
            ("bitrateMode", if constant { "constant" } else { "variable" }.into()),
            ("alpha", "discard".into()),
            ("hardwareAcceleration", "no-preference".into()),
        ]);
        call(&encoder, "configure", &[&cfg]).map_err(|e| format!("configure failed: {e:?}"))?;
        if get(&encoder, "state").as_string().is_none_or(|s| s != "configured") {
            return Err("the encoder did not accept the configuration".into());
        }
        Ok(EncSession { encoder, queue, description, error, progress_ms, _closures: (on_output, on_error), submitted: None, emitted: 0, first_submit_ms: None })
    }
}

thread_local! {
    /// The profiles the browser encodes (`"baseline"`, `"main"`, `"high"`) and the largest frame
    /// verified for each. Empty until [`probe`] ran; an empty map = no H.264 encoding.
    static PROBED: RefCell<HashMap<&'static str, (u32, u32)>> = RefCell::new(HashMap::new());
    static SESSIONS: RefCell<HashMap<u32, EncSession>> = RefCell::new(HashMap::new());
    static NEXT_ID: Cell<u32> = const { Cell::new(1) };
    static EXPORTS: Cell<u64> = const { Cell::new(0) };
    static ENCODED: Cell<u64> = const { Cell::new(0) };
    static ENCODED_BYTES: Cell<u64> = const { Cell::new(0) };
}

/// Run `f` with the session `sid`, if it still exists.
fn with_session<R>(sid: u32, f: impl FnOnce(&mut EncSession) -> R) -> Option<R> {
    SESSIONS.with_borrow_mut(|s| s.get_mut(&sid).map(f))
}

/// The H.264 level idc a frame rate and size need, as annex A's level table expects it: 720p30 →
/// 3.1, 1080p30/60 → 4.0/4.2, 4K30/60 → 5.1/5.2.
fn level_for(w: u32, h: u32, fps: f64) -> u8 {
    let mbs = (f64::from(w.div_ceil(16)) * f64::from(h.div_ceil(16))).max(1.0);
    let frame_mbs = mbs * fps;
    // (MaxMBPS, MaxFS, level_idc) of the levels in common use.
    const TABLE: [(f64, f64, u8); 6] = [
        (216000.0, 3600.0, 31),  // 3.1: up to 720p30
        (245760.0, 3600.0, 40),  // 4.0: up to 1080p30 (and 720p60)
        (522240.0, 3600.0, 42),  // 4.2: up to 1080p60
        (589824.0, 8192.0, 50),  // 5.0
        (983040.0, 8192.0, 51),  // 5.1: up to 4K30
        (2073600.0, 8192.0, 52), // 5.2: up to 4K60
    ];
    for (mbps, fs, level) in TABLE {
        if frame_mbs <= mbps && mbs <= fs {
            return level;
        }
    }
    52
}

/// The codec string for a profile and level, in the form browsers parse (`avc1.640028`).
fn codec_string(profile: H264Profile, level: u8) -> String {
    let (p, c) = match profile {
        H264Profile::Baseline => (0x42, 0xE0),
        H264Profile::Main => (0x4D, 0x40),
        H264Profile::High | H264Profile::High10 => (0x64, 0x00),
    };
    format!("avc1.{p:02X}{c:02X}{level:02X}")
}

fn profile_id(profile: H264Profile) -> &'static str {
    match profile {
        H264Profile::Baseline => "baseline",
        H264Profile::Main => "main",
        H264Profile::High | H264Profile::High10 => "high",
    }
}

/// Probe whether the browser encodes H.264, per profile and up to 1080p or 4K (sets
/// `filmcraft.info().webcodecsEncode`). This cannot know an export's exact configuration; it
/// verifies each profile at both frame sizes, and the factory only takes exports within what was
/// proven.
pub async fn probe() {
    let Some(ve) = ctor("VideoEncoder") else {
        crate::set_info("webcodecsEncode", json!(false));
        return;
    };
    if web_sys::window().and_then(|w| w.location().search().ok()).is_some_and(|s| s.contains("nowebcodecs")) {
        crate::set_info("webcodecsEncode", json!("disabled"));
        return;
    }
    // (profile, codec string at 1080p level 4.0, at 4K level 5.1)
    const CANDIDATES: [(&str, &str, &str); 3] =
        [("baseline", "avc1.42E028", "avc1.42E033"), ("main", "avc1.4D4028", "avc1.4D4033"), ("high", "avc1.640028", "avc1.640033")];
    let mut found: Vec<(&str, (u32, u32))> = Vec::new();
    for (profile, c1080, c4k) in CANDIDATES {
        for (codec, w, h) in [(c4k, 3840u32, 2160u32), (c1080, 1920u32, 1080u32)] {
            let cfg = obj(&[
                ("codec", codec.into()),
                ("width", w.into()),
                ("height", h.into()),
                ("bitrate", 8_000_000u32.into()),
                ("framerate", 30u32.into()),
                ("avc", obj(&[("format", "avc".into())])),
            ]);
            let Ok(p) = call(&ve, "isConfigSupported", &[&cfg]).and_then(|p| p.dyn_into::<js_sys::Promise>()) else {
                continue;
            };
            if let Ok(r) = wasm_bindgen_futures::JsFuture::from(p).await
                && get(&r, "supported").as_bool() == Some(true)
            {
                found.push((profile, (w, h)));
                break; // 4K verified; everything smaller is covered
            }
        }
    }
    crate::set_info("webcodecsEncode", json!(found.iter().map(|(p, _)| *p).collect::<Vec<_>>()));
    PROBED.with(|s| *s.borrow_mut() = found.into_iter().collect());
}

/// Register the encoder factory (when the probe verified at least one profile).
pub fn install() {
    if PROBED.with(|s| !s.borrow().is_empty()) {
        filmcraft_engine::export::register_encoder(h264_factory);
    }
}

/// Live counters for `filmcraft.info()`.
pub fn stats() -> serde_json::Value {
    json!({
        "supported": PROBED.with(|s| s.borrow().keys().copied().collect::<Vec<_>>()),
        "sessions": SESSIONS.with(|s| s.borrow().len()),
        "exports": EXPORTS.get(),
        "encoded": ENCODED.get(),
        "bytes": ENCODED_BYTES.get(),
    })
}

/// The encoder the factory hands the export: the session id plus the per-export facts the trait
/// asks for.
struct WcH264 {
    sid: u32,
    w: u16,
    h: u16,
    rate: FrameRate,
    signal: ColorSignal,
    /// The number of packets already handed to the export — the running DTS.
    emitted: u64,
    /// The first output's PTS, for the edit list if a reordering encoder shifts it.
    first_pts: Option<i64>,
    /// Frames between forced keyframes.
    keyint: u64,
    flushed: bool,
}

impl Drop for WcH264 {
    fn drop(&mut self) {
        let sid = self.sid;
        let _ = with_session(sid, |s| {
            let _ = call(&s.encoder, "close", &[]);
        });
        SESSIONS.with_borrow_mut(|s| {
            s.remove(&sid);
        });
    }
}

impl VideoEncoder for WcH264 {
    fn sample_entry(&self) -> SampleEntry {
        let desc = with_session(self.sid, |s| s.description.borrow().clone()).flatten();
        let cfg = match desc {
            Some(desc) => AvcConfig::parse(&desc).unwrap_or_else(|e| {
                // an avcC the muxer cannot parse must not ship: the export fails on it loudly
                log::error!("WebCodecs avcC parse failed: {e:?}");
                AvcConfig::default()
            }),
            // Unreachable in practice — the muxer opens 16 frames in, the first chunk long since
            // delivered — and a stalled encoder fails the export before the file is finished.
            None => {
                log::error!("WebCodecs encoder: no avcC when the muxer asked for it");
                AvcConfig::default()
            }
        };
        let mut e = SampleEntry::avc(cfg, self.w, self.h);
        self.signal.apply_to(&mut e, false);
        e
    }

    fn timescale(&self) -> u32 {
        self.rate.num as u32
    }

    fn encode(&mut self, f: &EncoderFrame) -> filmcraft_engine::export::Result<Vec<EncodedPacket>> {
        let (sid, rate, keyint) = (self.sid, self.rate, self.keyint);
        let (emitted, first_pts) = (&mut self.emitted, &mut self.first_pts);
        with_session(sid, |s| {
            if let Some(e) = s.take_error() {
                return Err(enc_err(format!("WebCodecs encoder failed: {e}")));
            }
            // a step that re-encodes a batch (a pending render retry) submits nothing new: the
            // session remembers the last frame it took
            if s.submitted.is_none_or(|last| f.index > last) {
                // a healthy encoder says its first keyframe within milliseconds; one that says
                // nothing at all this long has stalled, and the export must fail, not hang
                if s.emitted == 0 && s.first_submit_ms.is_some_and(|t0| now_ms() - t0 > FIRST_OUTPUT_TIMEOUT_MS) {
                    return Err(enc_err("the WebCodecs encoder produced no output"));
                }
                if s.in_flight() >= MAX_IN_FLIGHT {
                    return Err(enc_err("the WebCodecs encoder stopped delivering frames"));
                }
                let key = keyint == 0 || f.index.is_multiple_of(keyint);
                s.submit(f, rate, key).map_err(enc_err)?;
            }
            Ok(s.drain(rate, emitted, first_pts))
        })
        .unwrap_or_else(|| Err(enc_err("the WebCodecs encoder session is gone")))
    }

    fn flush(&mut self) -> filmcraft_engine::export::Result<Vec<EncodedPacket>> {
        let (sid, rate) = (self.sid, self.rate);
        let (emitted, first_pts, flushed) = (&mut self.emitted, &mut self.first_pts, &mut self.flushed);
        with_session(sid, |s| {
            if let Some(e) = s.take_error() {
                return Err(enc_err(format!("WebCodecs encoder failed: {e}")));
            }
            if !*flushed {
                // flush() completes the queued encodes; its promise resolving is not needed — the
                // output callback delivering the last chunks is what the next drain sees
                let _ = call(&s.encoder, "flush", &[]);
                *flushed = true;
            }
            let packets = s.drain(rate, emitted, first_pts);
            if s.in_flight() > 0 {
                if now_ms() - s.progress_ms.get() > FLUSH_TIMEOUT_MS {
                    return Err(enc_err("the WebCodecs encoder did not finish its last frames"));
                }
                // like a Blob read still loading: the export step retries on a later pump
                pending::mark();
            }
            Ok(packets)
        })
        .unwrap_or_else(|| Err(enc_err("the WebCodecs encoder session is gone")))
    }

    fn media_start(&self) -> Option<i64> {
        self.first_pts.filter(|&pts| pts > 0)
    }

    fn hardware(&self) -> Option<&'static str> {
        Some("WebCodecs")
    }
}

/// The factory: registered ahead of the software encoder, takes only what it verified.
pub fn h264_factory(format: Format, w: u32, h: u32, rate: FrameRate, s: &ExportSettings) -> Option<FactoryResult> {
    if format != Format::H264 {
        return None;
    }
    // hardware encoding is opt-in per export, exactly like VideoToolbox and NVENC
    if s.hardware_encoding != HardwareEncoding::Auto {
        return None;
    }
    let decline = |why: &'static str| -> Option<FactoryResult> {
        note_hw_encode_declined_by("WebCodecs", why);
        None
    };
    if !matches!(s.h264_pass, H264Pass::Single) {
        return decline("two-pass VBR");
    }
    if s.h264_profile == H264Profile::High10 {
        return decline("High 10 (10-bit)");
    }
    if s.signal.is_hdr() {
        return decline("HDR");
    }
    // the browser hands out length-prefixed samples with their description; MXF wants Annex B
    if s.format.is_mxf() {
        return decline("the MXF byte-stream format");
    }
    let Some((max_w, max_h)) = PROBED.with(|p| p.borrow().get(profile_id(s.h264_profile)).copied()) else {
        return decline("this browser does not encode H.264");
    };
    if w > max_w || h > max_h {
        return decline("a frame size beyond what this browser's encoder verified");
    }
    let fps = rate.num as f64 / rate.den as f64;
    let level = s.h264_level.unwrap_or_else(|| level_for(w, h, fps));
    let codec = codec_string(s.h264_profile, level);
    let bitrate = s.bitrate_kbps.max(100).saturating_mul(1000);
    let constant = matches!(s.bitrate_mode, BitrateMode::Cbr);
    let keyint = u64::from(s.keyframe_distance.filter(|k| *k > 0).unwrap_or_else(|| (fps * 2.0).round().max(1.0) as u32));
    let sid = NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id.wrapping_add(1));
        id
    });
    match EncSession::new(&codec, w, h, fps, bitrate, constant) {
        Ok(sess) => {
            SESSIONS.with_borrow_mut(|m| {
                m.insert(sid, sess);
            });
            EXPORTS.with(|n| n.set(n.get() + 1));
            Some(Ok(Box::new(WcH264 {
                sid,
                w: u16::try_from(w).unwrap_or(u16::MAX),
                h: u16::try_from(h).unwrap_or(u16::MAX),
                rate,
                signal: s.signal,
                emitted: 0,
                first_pts: None,
                keyint,
                flushed: false,
            })))
        }
        Err(e) => {
            log::warn!("WebCodecs encoder declined: {e}");
            decline("constructing the browser encoder failed")
        }
    }
}
