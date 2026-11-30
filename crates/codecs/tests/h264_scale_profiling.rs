//! Manual profiling of H.264 decode cost against resolution and `FrameRequest.scale` — the
//! evidence base of the web scrub-latency work. Ignored by default: it generates media with
//! ffmpeg and times real decoding (minutes on a slow box). Run it explicitly with
//! `cargo test -p filmcraft-codecs --test h264_scale_profiling -- --ignored --nocapture`.
//!
//! The numbers vary by machine; the relations do not:
//!
//! - decoding the same content costs several times more at 1080p than at 480p, so a real
//!   half-resolution proxy asset genuinely cuts the decode bill;
//! - `FrameRequest.scale` does not reach the H.264 decode path: a 0.5-scale request returns the
//!   full-resolution frame and pays the full-resolution decode (asserted below by the returned
//!   dimensions), so "show the Program at half resolution while scrubbing" saves compositing but
//!   not decoding — a 480p proxy has to be a separate asset, not a scale hint on the same file.

#[path = "it/common/mod.rs"]
mod common;

use common::*;
use filmcraft_media::FrameRequest;
use std::time::Instant;

/// One sequential decode pass over a freshly opened copy of `file`, `frames` frames at `scale`.
/// A fresh source each pass — the GOP cache would otherwise serve a warm pass from the previous
/// one. Returns the elapsed milliseconds and the first frame's dimensions.
fn decode_pass(name: &str, file: &std::path::Path, frames: i64, scale: f32) -> (f64, (u32, u32)) {
    let src = filmcraft_codecs::open_bytes(name, bytes(file)).expect("open");
    let rate = src.info().frame_rate();
    let start = Instant::now();
    let mut dims = None;
    for i in 0..frames {
        let f = src.video_frame(FrameRequest { time: rate.tick_of(i), scale }).expect("decode");
        if i == 0 {
            dims = Some((f.width, f.height));
        }
    }
    (start.elapsed().as_secs_f64() * 1000.0, dims.expect("a frame"))
}

/// The same four seconds of `testsrc2` as an H.264 file: every frame differs, a fixed GOP of
/// one second, so a sequential pass decodes each picture once.
fn clip_args(size: &str) -> Vec<String> {
    vec![
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("testsrc2=size={size}:rate=30"),
        "-t".into(),
        "4".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-x264-params".into(),
        "keyint=30:min-keyint=30:scenecut=0".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
    ]
}

#[test]
#[ignore = "manual profiling: generates media with ffmpeg and times real decoding"]
fn h264_decode_cost_by_resolution_and_scale() {
    let ff = filmcraft_testkit::require_ffmpeg!();
    let (a1080, a480) = (clip_args("1920x1080"), clip_args("854x480"));
    let (r1080, r480): (Vec<&str>, Vec<&str>) = (a1080.iter().map(String::as_str).collect(), a480.iter().map(String::as_str).collect());
    let f1080 = fixture(&ff, "profiling_h264_1080p.mp4", &r1080).expect("1080p fixture");
    let f480 = fixture(&ff, "profiling_h264_480p.mp4", &r480).expect("480p fixture");

    let probe = filmcraft_codecs::open_bytes("profiling_h264_1080p.mp4", bytes(&f1080)).expect("open");
    let rate = probe.info().frame_rate();
    let frames = rate.frame_at(probe.info().duration);
    assert!(frames >= 100, "{frames} frames: the clip is too short to profile");

    // warm-up pass per file (first-run decoder costs, disk cache), then the measured passes
    let (warm1080, _) = decode_pass("profiling_h264_1080p.mp4", &f1080, frames, 1.0);
    let (warm480, _) = decode_pass("profiling_h264_480p.mp4", &f480, frames, 1.0);
    let (full1080, dims1080) = decode_pass("profiling_h264_1080p.mp4", &f1080, frames, 1.0);
    let (half1080, dims_half) = decode_pass("profiling_h264_1080p.mp4", &f1080, frames, 0.5);
    let (full480, dims480) = decode_pass("profiling_h264_480p.mp4", &f480, frames, 1.0);

    println!("H.264 decode profiling: {frames} frames, {rate:?}");
    println!("  warm-up       1080p: {:8.1} ms total", warm1080);
    println!("  warm-up        480p: {:8.1} ms total", warm480);
    println!("  1080p  scale 1.0  {:?}: {:8.1} ms total, {:6.2} ms/frame", dims1080, full1080, full1080 / frames as f64);
    println!("  1080p  scale 0.5  {:?}: {:8.1} ms total, {:6.2} ms/frame", dims_half, half1080, half1080 / frames as f64);
    println!("   480p  scale 1.0  {:?}: {:8.1} ms total, {:6.2} ms/frame", dims480, full480, full480 / frames as f64);
    println!("  ratio 1080p / 480p decode: {:.2}x", full1080 / full480.max(1e-9));

    // The claim this test pins: the H.264 path ignores `FrameRequest.scale` — a half-scale
    // request still returns (and pays for) the full-resolution picture.
    assert_eq!(dims1080, (1920, 1080), "the 1080p clip decodes at its own size");
    assert_eq!(dims_half, (1920, 1080), "a 0.5-scale request on the H.264 path returns the full-resolution frame: the scale hint does not reach the decoder");
    assert_eq!(dims480, (854, 480), "the 480p clip decodes at its own size");
    // A real proxy is a genuinely smaller decode: same content, ~5x fewer pixels.
    println!("  pixels 1080p / 480p: {:.2}x (the ceiling on the decode-time ratio)", (1920.0 * 1080.0) / (854.0 * 480.0));
}
