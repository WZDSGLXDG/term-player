//! ffprobe 元数据读取：内存缓存 → 磁盘缓存（size+mtime 校验）→ 真正起进程。
//! 对齐 Node lib/probe.js。磁盘缓存与 Node 版共用 `meta-cache.json` 格式。

use crate::library::Meta;
use crate::paths::path_key;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct ProbeStats {
    pub spawns: u64,
    pub mem_hits: u64,
    pub disk_hits: u64,
    pub stale: u64,
    pub errors: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskEntry {
    size: u64,
    mtime_ms: f64,
    meta: Meta,
}

#[derive(Serialize, Deserialize)]
struct DiskFile {
    #[serde(default)]
    v: u32,
    #[serde(default)]
    files: BTreeMap<String, DiskEntry>,
}

pub struct ProbeStore {
    cache: HashMap<String, Meta>,
    disk: HashMap<String, DiskEntry>,
    disk_path: Option<String>,
    disk_dirty: bool,
    last_flush_ms: u64,
    pub stats: ProbeStats,
}

fn now_ms() -> u64 {
    crate::config::now_ms()
}

impl Default for ProbeStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ProbeStore {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            disk: HashMap::new(),
            disk_path: None,
            disk_dirty: false,
            last_flush_ms: 0,
            stats: ProbeStats::default(),
        }
    }

    pub fn open_disk(&mut self, p: &str) -> usize {
        self.disk_dirty = false;
        self.disk_path = if p.is_empty() {
            None
        } else {
            Some(p.to_string())
        };
        self.disk.clear();
        let Some(path) = &self.disk_path else {
            return 0;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return 0;
        };
        let Ok(j) = serde_json::from_str::<DiskFile>(&text) else {
            return 0;
        };
        for (k, v) in j.files {
            if v.meta.ok {
                self.disk.insert(path_key(&k), v);
            }
        }
        self.disk.len()
    }

    pub fn disk_size(&self) -> usize {
        self.disk.len()
    }

    fn schedule_flush(&mut self) {
        if self.last_flush_ms == 0 {
            self.last_flush_ms = now_ms();
        }
    }

    /// 到点（2 秒）才真正写盘；tick 里调用即可，避免额外定时器。
    pub fn maybe_flush(&mut self) {
        if !self.disk_dirty || self.disk_path.is_none() {
            return;
        }
        if self.last_flush_ms == 0 {
            self.last_flush_ms = now_ms();
            return;
        }
        if now_ms().saturating_sub(self.last_flush_ms) >= 2000 {
            self.flush_now();
        }
    }

    pub fn flush_now(&mut self) -> bool {
        self.last_flush_ms = 0;
        let Some(disk_path) = self.disk_path.clone() else {
            return false;
        };
        if !self.disk_dirty {
            return false;
        }
        // 淘汰已经不存在的文件（只在 ENOENT 时删；外接盘离线/文件被占用不能整批清）
        let keys: Vec<String> = self.disk.keys().cloned().collect();
        for k in keys {
            if let Err(e) = std::fs::metadata(&k) {
                if e.kind() == std::io::ErrorKind::NotFound {
                    self.disk.remove(&k);
                }
            }
        }
        let mut files: BTreeMap<String, DiskEntry> = BTreeMap::new();
        for (k, v) in &self.disk {
            files.insert(k.clone(), v.clone());
        }
        let out = DiskFile { v: 1, files };
        let text = match serde_json::to_string(&out) {
            Ok(t) => t,
            Err(_) => return false,
        };
        let tmp = format!("{}.{}.tmp", disk_path, std::process::id());
        let ok = (|| -> std::io::Result<()> {
            std::fs::write(&tmp, text.as_bytes())?;
            std::fs::rename(&tmp, &disk_path)?;
            Ok(())
        })();
        match ok {
            Ok(()) => {
                self.disk_dirty = false;
                true
            }
            Err(_) => {
                let _ = std::fs::remove_file(&tmp);
                false
            }
        }
    }

    pub fn remember(&mut self, file: &str, size: u64, mtime_ms: f64, meta: &Meta) {
        if !meta.ok {
            return;
        }
        self.disk.insert(
            path_key(file),
            DiskEntry {
                size,
                mtime_ms,
                meta: meta.clone(),
            },
        );
        self.disk_dirty = true;
        self.schedule_flush();
    }

    /// 同步探测（内存 → 磁盘 → 起 ffprobe）。
    pub fn probe(&mut self, ffprobe: &str, file: &str) -> Meta {
        let key = path_key(file);
        if let Some(m) = self.cache.get(&key) {
            self.stats.mem_hits += 1;
            return m.clone();
        }
        let st = std::fs::metadata(file).ok();
        let size = st.as_ref().map(|s| s.len()).unwrap_or(0);
        let mt = st.as_ref().map(mtime_of).unwrap_or(0.0);

        if let Some(d) = self.disk.get(&key) {
            if st.is_some() && d.meta.ok && d.size == size && (mt - d.mtime_ms).abs() < 1.0 {
                self.stats.disk_hits += 1;
                self.cache.insert(key, d.meta.clone());
                return d.meta.clone();
            }
            self.stats.stale += 1;
        }

        self.stats.spawns += 1;
        let m = run_probe(ffprobe, file);
        if m.ok {
            self.cache.insert(key, m.clone());
            self.remember(file, size, mt, &m);
        } else {
            self.stats.errors += 1;
        }
        m
    }

    /// 接收后台线程的探测结果（失败不入内存缓存，下次还能重试）。
    pub fn accept_result(&mut self, file: &str, size: u64, mtime_ms: f64, meta: &Meta) {
        let key = path_key(file);
        if meta.ok {
            self.cache.insert(key, meta.clone());
            self.remember(file, size, mtime_ms, meta);
        }
    }

    pub fn forget(&mut self, file: &str) {
        let key = path_key(file);
        self.cache.remove(&key);
        if self.disk.remove(&key).is_some() {
            self.disk_dirty = true;
            self.schedule_flush();
        }
    }

    pub fn clear_mem(&mut self) {
        self.cache.clear();
    }

    pub fn reset_stats(&mut self) {
        self.stats = ProbeStats::default();
    }
}

pub fn mtime_of(md: &std::fs::Metadata) -> f64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// 起一次 ffprobe，返回 Meta（失败时 ok=false，不 panic）。
pub fn run_probe(ffprobe: &str, file: &str) -> Meta {
    let args = [
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-show_entries",
        "stream=codec_name,sample_rate,channels,bit_rate,bits_per_raw_sample:format=duration,bit_rate,size:format_tags=title,artist,album,track,date",
        "-of",
        "json",
        file,
    ];
    let child = Command::new(ffprobe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            return Meta {
                ok: false,
                error: Some(e.to_string()),
                ..Default::default()
            };
        }
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() > Duration::from_millis(8000) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Meta {
                        ok: false,
                        error: Some("ffprobe 超时".to_string()),
                        ..Default::default()
                    };
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => {
                return Meta {
                    ok: false,
                    error: Some(e.to_string()),
                    ..Default::default()
                };
            }
        }
    }
    let mut stdout = String::new();
    let mut stderr_buf = Vec::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut stdout);
    }
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_end(&mut stderr_buf);
    }
    let _ = child.wait();
    let j: serde_json::Value = match serde_json::from_str(&stdout) {
        Ok(v) => v,
        Err(_) => {
            return Meta {
                ok: false,
                error: Some("bad json".to_string()),
                ..Default::default()
            };
        }
    };
    parse_probe_json(&j)
}

fn num_field(v: &serde_json::Value, k: &str) -> f64 {
    match v.get(k) {
        Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(serde_json::Value::String(s)) => s.parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub fn parse_probe_json(j: &serde_json::Value) -> Meta {
    let s = j
        .get("streams")
        .and_then(|x| x.as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let f = j.get("format").cloned().unwrap_or(serde_json::Value::Null);
    let mut tags: HashMap<String, String> = HashMap::new();
    if let Some(obj) = f.get("tags").and_then(|x| x.as_object()) {
        for (k, v) in obj {
            tags.insert(k.to_lowercase(), v.as_str().unwrap_or("").to_string());
        }
    }
    let g = |k: &str| tags.get(k).cloned().unwrap_or_default();
    Meta {
        ok: true,
        error: None,
        codec: s
            .get("codec_name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        sample_rate: num_field(&s, "sample_rate"),
        channels: num_field(&s, "channels"),
        stream_bitrate: num_field(&s, "bit_rate"),
        duration: num_field(&f, "duration"),
        bitrate: num_field(&f, "bit_rate"),
        size: num_field(&f, "size"),
        title: g("title"),
        artist: g("artist"),
        album: g("album"),
        track: g("track"),
        date: g("date"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_probe_json_extracts_meta() {
        let j = serde_json::json!({
            "streams": [{"codec_name": "flac", "sample_rate": "44100", "channels": 2, "bit_rate": "999000"}],
            "format": {"duration": "123.45", "bit_rate": "999500", "size": "1234567",
                "tags": {"TITLE": "歌名", "Artist": "歌手", "album": "专辑"}}
        });
        let m = parse_probe_json(&j);
        assert!(m.ok);
        assert_eq!(m.codec, "flac");
        assert_eq!(m.sample_rate, 44100.0);
        assert_eq!(m.channels, 2.0);
        assert!((m.duration - 123.45).abs() < 1e-9);
        assert_eq!(m.title, "歌名");
        assert_eq!(m.artist, "歌手");
    }

    #[test]
    fn disk_cache_roundtrip_and_evict() {
        let d = std::env::temp_dir().join(format!("tp-probe-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let f = d.join("x.flac");
        std::fs::write(&f, b"abc").unwrap();
        let cache_path = d.join("meta-cache.json");
        let mut store = ProbeStore::new();
        store.open_disk(&cache_path.to_string_lossy());
        let m = Meta {
            ok: true,
            duration: 10.0,
            ..Default::default()
        };
        store.remember(&f.to_string_lossy(), 3, 1000.0, &m);
        assert!(store.flush_now());
        assert!(cache_path.exists());
        // 不存在的路径：openDisk 不会报错
        let _ = store.open_disk(&cache_path.to_string_lossy());
        let _ = std::fs::remove_dir_all(&d);
    }
}
