//! 联调示例：对真实 share-music 走一遍「远程歌 → mpv 拉 /media 流播放」全链路，
//! 直接校验 /media 字节流（Range 206 + 内容类型 + MP3 帧头）并驱动 mpv 播放/seek/暂停。
//!
//! 用法（PowerShell）：
//!   $env:TP_REMOTE_BASE='https://star.tail055963.ts.net:8443';
//!   $env:TP_REMOTE_TOKEN='<token>';
//!   cargo run --example remote_play_e2e
//! 可选环境变量：TP_REMOTE_SONG（按歌名子串挑歌）、TP_REMOTE_BITRATE（默认 96）、
//! TP_AO（传给 mpv 的 --ao，例如 null 可静音测试）。无音频设备的环境可设 TP_AO=null。

use std::time::Duration;

use tp::backend::{BackendOpts, LoadOpts, MpvBackend};
use tp::eq::EqState;
use tp::remote::{scan_list, ScanOpts};

fn wait(backend: &MpvBackend, ms: u64) {
    let mut left = ms;
    while left > 0 {
        backend.poll_tick();
        std::thread::sleep(Duration::from_millis(100));
        left = left.saturating_sub(100);
    }
}

fn main() {
    let base = std::env::var("TP_REMOTE_BASE").expect("TP_REMOTE_BASE");
    let token = std::env::var("TP_REMOTE_TOKEN").expect("TP_REMOTE_TOKEN");
    let bitrate: u64 = std::env::var("TP_REMOTE_BITRATE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(96);
    let t0 = std::time::Instant::now();
    let songs = scan_list(&ScanOpts::new(&base, &token, true, bitrate)).expect("scan_list");
    println!(
        "scan ok: {} songs in {} ms",
        songs.len(),
        t0.elapsed().as_millis()
    );
    let filter = std::env::var("TP_REMOTE_SONG").unwrap_or_default();
    let song = songs
        .iter()
        .filter(|s| s.url.is_some())
        .find(|s| filter.is_empty() || s.name.contains(&filter))
        .or_else(|| songs.iter().find(|s| s.url.is_some()))
        .expect("没有带 url 的远程歌");
    let url = song.url.clone().unwrap();
    println!("song: {} ({} bytes)", song.name, song.size);
    println!("url: {}", url);

    // 1) 直接校验 /media 字节流：Range 206 + audio/mpeg + MP3 帧头
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .build(),
    );
    let mut res = agent
        .get(&url)
        .header("range", "bytes=0-2047")
        .call()
        .expect("/media 请求失败");
    let status = res.status().as_u16();
    let ctype = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let crange = res
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = res.body_mut().read_to_vec().expect("读 /media 响应体");
    let mp3_sync = bytes
        .windows(2)
        .any(|w| w[0] == 0xFF && (w[1] & 0xE0) == 0xE0);
    // 转码流可能以 ID3 标签开头（内嵌封面），帧同步不在前 2KB 内
    let mp3_id3 = bytes.starts_with(b"ID3");
    println!(
        "media: status={} type={} range={} bytes={} id3={} mp3_sync={}",
        status,
        ctype,
        crange,
        bytes.len(),
        mp3_id3,
        mp3_sync
    );
    let media_ok =
        status == 206 && ctype.contains("audio/mpeg") && !bytes.is_empty() && (mp3_id3 || mp3_sync);
    println!("media check: {}", if media_ok { "OK" } else { "FAIL" });

    // 2) mpv 拉同一 URL 播放、seek、暂停
    let exe = tp::backend::find_mpv(None).expect("找不到 mpv");
    let backend = MpvBackend::new(BackendOpts {
        exe,
        volume: 5.0,
        volume_max: 200.0,
        ao: std::env::var("TP_AO").unwrap_or_default(),
        eq: EqState::default(),
    });
    let t1 = std::time::Instant::now();
    backend
        .load(
            &url,
            0.0,
            0.0,
            &LoadOpts {
                paused: false,
                timeout_ms: 30000,
            },
        )
        .expect("mpv 载入远程流失败");
    println!("mpv loaded in {} ms", t1.elapsed().as_millis());
    wait(&backend, 2500);
    let p1 = backend.position();
    let dur = backend.duration();
    println!(
        "playing: state={} pos={:.2}s dur={:.1}s file={}",
        backend.state(),
        p1,
        dur,
        backend.file().unwrap_or_default()
    );
    let seek_to = 30.0;
    backend.seek(seek_to);
    wait(&backend, 1200);
    let p2 = backend.position();
    let seek_ok = backend.state() == "playing" && (p2 - seek_to).abs() < 3.0;
    println!(
        "after seek {:.0}s: pos={:.2}s {}",
        seek_to,
        p2,
        if seek_ok { "OK" } else { "FAIL" }
    );
    backend.pause();
    let pf = backend.position();
    wait(&backend, 800);
    let drift = (backend.position() - pf).abs();
    let pause_ok = backend.state() == "paused" && drift < 0.3;
    println!(
        "paused 0.8s drift={:.3}s {}",
        drift,
        if pause_ok { "OK" } else { "FAIL" }
    );
    backend.resume();
    wait(&backend, 800);
    let playing_ok = backend.state() == "playing" && backend.position() > p2;
    println!(
        "resumed: state={} pos={:.2}s",
        backend.state(),
        backend.position()
    );
    backend.dispose();

    let ok = media_ok && seek_ok && pause_ok && playing_ok && p1 > 0.0;
    println!("remote playback e2e: {}", if ok { "OK" } else { "FAIL" });
    if !ok {
        std::process::exit(1);
    }
}
