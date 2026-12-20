//! LRC 歌词：文本解码、解析、头部噪音剥离、跨文件夹匹配、增量索引。
//! 逐条对齐 Node lib/lyrics.js：匹配优先级 同名 > 归一化同名 > 元数据标题 > 互相包含。

use crate::library::{Song, AUDIO_EXT};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

pub const LRC_EXT: &[&str] = &[".lrc", ".txt", ".lrc8", ".ksc"];

// ---------- 文本解码：先严格 UTF-8，失败退回 GB18030 ----------
pub fn decode_text(buf: &[u8]) -> String {
    if buf.len() >= 3 && buf[0] == 0xef && buf[1] == 0xbb && buf[2] == 0xbf {
        return String::from_utf8_lossy(&buf[3..]).into_owned();
    }
    if buf.len() >= 2 && buf[0] == 0xff && buf[1] == 0xfe {
        let (s, _, _) = encoding_rs::UTF_16LE.decode(&buf[2..]);
        return s.into_owned();
    }
    if buf.len() >= 2 && buf[0] == 0xfe && buf[1] == 0xff {
        let (s, _, _) = encoding_rs::UTF_16BE.decode(&buf[2..]);
        return s.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(buf) {
        return s.to_string();
    }
    let (s, _, _) = encoding_rs::GB18030.decode(buf);
    s.into_owned()
}

fn ext_in_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let exts: Vec<String> = AUDIO_EXT
            .iter()
            .map(|e| e.trim_start_matches('.').to_string())
            .chain(["lrc".to_string(), "txt".to_string()])
            .collect();
        Regex::new(&format!(r"(?i)\.({})$", exts.join("|"))).unwrap()
    })
}

/// 归一化：去掉编号、括号内容、标点、空格，统一小写。
pub fn norm(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    static BRACKET_RE: OnceLock<Regex> = OnceLock::new();
    static FEAT_RE: OnceLock<Regex> = OnceLock::new();
    static SPACE_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"^\s*\d{1,3}\s*[-._、)．\]]\s*").unwrap());
    let bracket_re = BRACKET_RE.get_or_init(|| Regex::new(r"[\(（\[【].*?[\)）\]】]").unwrap());
    let feat_re = FEAT_RE.get_or_init(|| Regex::new(r"(?i)\b(feat|ft)\.?\s+.+$").unwrap());
    let space_re = SPACE_RE.get_or_init(|| Regex::new(r"[\s\u{3000}]+").unwrap());

    let mut t = s.to_lowercase();
    t = ext_in_name_re().replace(&t, "").into_owned();
    t = num_re.replace(&t, "").into_owned();
    t = bracket_re.replace_all(&t, " ").into_owned();
    t = feat_re.replace(&t, "").into_owned();
    t = space_re.replace_all(&t, "").into_owned();
    let strip: HashSet<char> = "_—–·、，,。.'\"!！?？~～:：;；/\\|`-".chars().collect();
    t.retain(|c| !strip.contains(&c));
    t.trim().to_string()
}

/// 「歌名 - 歌手 - 专辑」拆段。
pub fn name_parts(name: &str) -> Vec<String> {
    static EXT_RE: OnceLock<Regex> = OnceLock::new();
    static SEP_RE: OnceLock<Regex> = OnceLock::new();
    let ext_re = EXT_RE.get_or_init(|| Regex::new(r"(?i)\.[a-z0-9]{1,5}$").unwrap());
    let sep_re = SEP_RE.get_or_init(|| Regex::new(r"\s*[-–—]\s*").unwrap());
    let noext = ext_re.replace(name, "").into_owned();
    sep_re
        .split(&noext)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn push_unique(v: &mut Vec<String>, s: String) {
    if !s.is_empty() && !v.iter().any(|x| x == &s) {
        v.push(s);
    }
}

/// 一个名字生成多个候选键。
pub fn keys_of(name: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let full = norm(name);
    push_unique(&mut keys, full);
    let parts = name_parts(name);
    if parts.len() > 1 {
        let title_only = norm(&parts[0]);
        push_unique(&mut keys, title_only);
        let title_artist = norm(&format!("{} {}", parts[0], parts[1]));
        push_unique(&mut keys, title_artist);
    }
    keys
}

fn credit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(作词|作曲|编曲|词曲|词作者|曲作者|词|曲|吉他|贝斯|鼓|键盘|弦乐|民乐|管乐|小提琴|中提琴|大提琴|混音|母带|和声|伴唱|合唱|录音|录音室|制作人|出品人|监制|统筹|宣发|策划|设计|插画|封面|摄影|剪辑|动画|PV|MV|字幕|翻译|校对|音效|出品|发行|原唱|翻唱|演唱|曲绘|调校|后期|海报|OP|SP)\s*[:：]").unwrap())
}
fn credit2_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(小提琴|中提琴|大提琴|吉他|贝斯|鼓|键盘|弦乐|民乐|管乐)[^：:\s]{0,3}[：:]")
            .unwrap()
    })
}
fn notice_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(以下歌词|本站歌词|本歌词|歌词翻译|版权声明|版权)\s*[:：]?").unwrap()
    })
}
fn notice2_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(声明|说明|注)\s*[:：]").unwrap())
}
fn prefix_only_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[\u{4e00}-\u{9fa5}A-Za-z]{1,4}[：:]\s*$").unwrap())
}

#[derive(Clone, Debug, PartialEq)]
pub struct LrcLine {
    pub t: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedLrc {
    pub lines: Vec<LrcLine>,
    pub meta: HashMap<String, String>,
    pub offset_ms: i64,
}

/// 剥掉开头最多 12 行的歌名/制作人/说明性噪音。
pub fn strip_header(lines: &[LrcLine], meta: &HashMap<String, String>, hint: &str) -> Vec<LrcLine> {
    let ti = norm(meta.get("ti").map(|s| s.as_str()).unwrap_or(""));
    let ar = norm(meta.get("ar").map(|s| s.as_str()).unwrap_or(""));
    let parts: Vec<String> = if hint.is_empty() {
        Vec::new()
    } else {
        name_parts(hint)
            .iter()
            .map(|s| norm(s))
            .filter(|s| !s.is_empty())
            .collect()
    };
    let mut titles: HashSet<String> = HashSet::new();
    if !ti.is_empty() {
        titles.insert(ti.clone());
    }
    if !ti.is_empty() && !ar.is_empty() {
        titles.insert(norm(&format!("{}{}", ti, ar)));
        titles.insert(norm(&format!("{}{}", ar, ti)));
    }
    if parts.len() > 1 {
        for p in &parts {
            titles.insert(p.clone());
        }
        titles.insert(norm(&format!("{}{}", parts[0], parts[1])));
        titles.insert(norm(&format!("{}{}", parts[1], parts[0])));
    }

    let mut i = 0usize;
    while i < lines.len() && i < 12 {
        let t = lines[i].text.trim();
        let is_title = titles.contains(&norm(t));
        if t.is_empty()
            || credit_re().is_match(t)
            || credit2_re().is_match(t)
            || notice_re().is_match(t)
            || notice2_re().is_match(t)
            || prefix_only_re().is_match(t)
            || is_title
        {
            i += 1;
            continue;
        }
        break;
    }
    if i > 0 && i < lines.len() {
        lines[i..].to_vec()
    } else {
        lines.to_vec()
    }
}

/// 解析 LRC 文本。
pub fn parse_lrc(text: &str, hint: &str) -> ParsedLrc {
    static TS_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let ts_re =
        TS_RE.get_or_init(|| Regex::new(r"\[(\d{1,2}):(\d{1,2})(?:[.:](\d{1,3}))?\]").unwrap());
    let tag_re = TAG_RE.get_or_init(|| {
        Regex::new(r"(?i)^\[(ti|ar|al|by|offset|length|au|re|ve):(.*)\]$").unwrap()
    });
    let mut meta: HashMap<String, String> = HashMap::new();
    let mut lines: Vec<LrcLine> = Vec::new();
    let mut offset_ms: i64 = 0;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(cap) = tag_re.captures(line) {
            let k = cap[1].to_lowercase();
            let v = cap[2].trim().to_string();
            meta.insert(k.clone(), v.clone());
            if k == "offset" {
                if let Ok(n) = v.trim().parse::<i64>() {
                    offset_ms = n;
                }
            }
            continue;
        }
        let mut stamps: Vec<f64> = Vec::new();
        for cap in ts_re.captures_iter(line) {
            let mm: i64 = cap[1].parse().unwrap_or(0);
            let ss: i64 = cap[2].parse().unwrap_or(0);
            let ms: f64 = match cap.get(3) {
                Some(m) => {
                    let frac = m.as_str();
                    let n: i64 = frac.parse().unwrap_or(0);
                    match frac.len() {
                        1 => (n * 100) as f64,
                        2 => (n * 10) as f64,
                        _ => n as f64,
                    }
                }
                None => 0.0,
            };
            stamps.push((mm * 60 + ss) as f64 + ms / 1000.0);
        }
        if stamps.is_empty() {
            continue;
        }
        let body = ts_re.replace_all(line, "").trim().to_string();
        if body.is_empty() {
            continue;
        }
        for t in stamps {
            lines.push(LrcLine {
                t,
                text: body.clone(),
            });
        }
    }

    if offset_ms != 0 {
        for l in &mut lines {
            l.t = (l.t - offset_ms as f64 / 1000.0).max(0.0);
        }
    }
    lines.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let kept = strip_header(&lines, &meta, hint);
    ParsedLrc {
        lines: kept,
        meta,
        offset_ms,
    }
}

// ---------- 歌词库索引 ----------
#[derive(Clone, Debug)]
pub struct LyricItem {
    pub file: String,
    pub stem: String,
    pub keys: Vec<String>,
    pub title: String,
    pub artist: String,
    pub line_count: usize,
    pub parsed: ParsedLrc,
}

#[derive(Clone, Debug, Default)]
pub struct BuildStats {
    pub files: usize,
    pub parsed: usize,
    pub reused: usize,
}

#[derive(Clone, Debug)]
struct CacheEntry {
    mtime_ms: f64,
    size: u64,
    item: Option<LyricItem>,
}

/// 模块级增量缓存（对应 Node 的 parseCache / lastStats）。
#[derive(Default)]
pub struct LyricsCache {
    cache: HashMap<String, CacheEntry>,
    pub last_stats: BuildStats,
}

fn mtime_ms(md: &std::fs::Metadata) -> f64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn walk_lrc(dir: &Path, out: &mut Vec<String>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let full = dir.join(&name);
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            walk_lrc(&full, out, depth + 1);
        } else if ft.is_file() {
            let ext = Path::new(&name)
                .extension()
                .map(|x| format!(".{}", x.to_string_lossy().to_lowercase()))
                .unwrap_or_default();
            if LRC_EXT.contains(&ext.as_str()) {
                out.push(full.to_string_lossy().into_owned());
            }
        }
    }
}

impl LyricsCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }

    pub fn stats(&self) -> BuildStats {
        self.last_stats.clone()
    }

    /// 构建索引。`force=true` 时忽略缓存全量重解析。
    pub fn build_index(&mut self, dirs: &[String], force: bool) -> Vec<LyricItem> {
        let mut files: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for d in dirs {
            let mut batch = Vec::new();
            walk_lrc(Path::new(d), &mut batch, 0);
            for f in batch {
                let key = crate::paths::path_key(&f);
                if seen.insert(key) {
                    files.push(f);
                }
            }
        }

        let mut index: Vec<LyricItem> = Vec::new();
        let mut alive: HashSet<String> = HashSet::new();
        let mut parsed = 0usize;
        let mut reused = 0usize;

        for file in &files {
            let key = crate::paths::path_key(file);
            let Ok(st) = std::fs::metadata(file) else {
                continue;
            };
            alive.insert(key.clone());
            let mt = mtime_ms(&st);
            let size = st.len();

            let hit = if force { None } else { self.cache.get(&key) };
            if let Some(h) = hit {
                if h.mtime_ms == mt && h.size == size {
                    if let Some(item) = &h.item {
                        index.push(item.clone());
                    }
                    reused += 1;
                    continue;
                }
            }

            let p = Path::new(file);
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parsed_lrc = match std::fs::read(file) {
                Ok(buf) => parse_lrc(&decode_text(&buf), &stem),
                Err(_) => continue,
            };
            if parsed_lrc.lines.is_empty() {
                self.cache.insert(
                    key,
                    CacheEntry {
                        mtime_ms: mt,
                        size,
                        item: None,
                    },
                );
                continue;
            }
            let item = LyricItem {
                file: file.clone(),
                stem,
                keys: keys_of(
                    p.file_stem()
                        .map(|s| s.to_string_lossy())
                        .as_deref()
                        .unwrap_or(""),
                ),
                title: norm(parsed_lrc.meta.get("ti").map(|s| s.as_str()).unwrap_or("")),
                artist: norm(parsed_lrc.meta.get("ar").map(|s| s.as_str()).unwrap_or("")),
                line_count: parsed_lrc.lines.len(),
                parsed: parsed_lrc,
            };
            self.cache.insert(
                key,
                CacheEntry {
                    mtime_ms: mt,
                    size,
                    item: Some(item.clone()),
                },
            );
            index.push(item);
            parsed += 1;
        }

        let alive_ref = &alive;
        self.cache.retain(|k, _| alive_ref.contains(k));
        self.last_stats = BuildStats {
            files: files.len(),
            parsed,
            reused,
        };
        index
    }
}

#[derive(Clone, Debug)]
pub struct LyricMatch {
    pub item: LyricItem,
    pub score: u32,
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 匹配歌词：评分规则与 Node 版一致。`None` 表示没有达到 40 分的候选。
pub fn match_song(song: &Song, index: &[LyricItem]) -> Option<LyricMatch> {
    if index.is_empty() {
        return None;
    }
    let base_low = song.base.to_lowercase();
    let meta_title = song
        .meta
        .as_ref()
        .map(|m| m.title.clone())
        .unwrap_or_default();

    let mut song_keys: Vec<String> = Vec::new();
    for k in [
        norm(&song.base),
        norm(&song.name),
        if !meta_title.is_empty() {
            norm(&meta_title)
        } else {
            String::new()
        },
    ] {
        push_unique(&mut song_keys, k);
    }
    for k in keys_of(&song.base) {
        push_unique(&mut song_keys, k);
    }
    if !meta_title.is_empty() {
        for k in keys_of(&meta_title) {
            push_unique(&mut song_keys, k);
        }
    }

    let mut best: Option<&LyricItem> = None;
    let mut best_score: u32 = 0;

    for item in index {
        let mut score: u32 = 0;
        if !item.stem.is_empty() && item.stem.to_lowercase() == base_low {
            score = 100;
        }
        if score < 90 {
            for k in &item.keys {
                if song_keys.contains(k) {
                    score = score.max(90);
                    break;
                }
            }
        }
        if score < 80 && !item.title.is_empty() && song_keys.iter().any(|k| k == &item.title) {
            score = score.max(80);
        }
        if score < 60 {
            for k in &item.keys {
                let kl = utf16_len(k);
                if kl < 2 {
                    continue;
                }
                for sk in &song_keys {
                    let sl = utf16_len(sk);
                    if sl < 2 {
                        continue;
                    }
                    if sk.contains(k.as_str()) || k.contains(sk.as_str()) {
                        let ratio = (sl.min(kl) as f64) / (sl.max(kl) as f64);
                        if ratio >= 0.6 {
                            // JS Math.round：.5 向 +∞
                            score = score.max(40 + ((ratio * 20.0) + 0.5).floor() as u32);
                        }
                    }
                }
            }
        }
        let better = score > best_score
            || (score == best_score
                && best
                    .map(|b| item.line_count > b.line_count)
                    .unwrap_or(false));
        if better {
            best_score = score;
            best = Some(item);
        }
    }
    match best {
        Some(b) if best_score >= 40 => Some(LyricMatch {
            item: b.clone(),
            score: best_score,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Meta;

    #[test]
    fn parse_basic_with_header_noise() {
        let text = "[ti:迷鸟]\n[ar:洛天依]\n[00:00.00]作词：张三\n[00:01.50]作曲 : 李四\n[00:03.00]第一句歌词\n[00:05.00]第二句歌词\n";
        let p = parse_lrc(text, "迷鸟");
        assert_eq!(p.lines.len(), 2);
        assert_eq!(p.lines[0].text, "第一句歌词");
        assert!((p.lines[0].t - 3.0).abs() < 1e-9);
        assert_eq!(p.lines[1].text, "第二句歌词");
    }

    #[test]
    fn parse_multi_timestamp_and_offset() {
        let text = "[00:10.00][00:20.00]副歌\n[offset:2000]\n";
        let p = parse_lrc(text, "");
        assert_eq!(p.lines.len(), 2);
        assert!((p.lines[0].t - 8.0).abs() < 1e-9);
        assert!((p.lines[1].t - 18.0).abs() < 1e-9);
    }

    #[test]
    fn norm_strips_numbers_and_brackets() {
        assert_eq!(norm("01. 歌名（Live） - 歌手"), "歌名歌手");
        assert_eq!(norm("Feat. 某人"), "");
    }

    #[test]
    fn keys_of_title_artist() {
        let k = keys_of("01. 迷鸟 - 洛天依 - 专辑.mp3");
        assert!(k.iter().any(|x| x == "迷鸟洛天依专辑"));
        assert!(k.iter().any(|x| x == "迷鸟"));
        assert!(k.iter().any(|x| x == "迷鸟洛天依"));
    }

    #[test]
    fn match_exact_and_fuzzy() {
        let item = LyricItem {
            file: "a.lrc".into(),
            stem: "迷鸟".into(),
            keys: keys_of("迷鸟"),
            title: norm("迷鸟"),
            artist: String::new(),
            line_count: 2,
            parsed: ParsedLrc {
                lines: vec![
                    LrcLine {
                        t: 1.0,
                        text: "a".into(),
                    },
                    LrcLine {
                        t: 2.0,
                        text: "b".into(),
                    },
                ],
                ..Default::default()
            },
        };
        let mut s = Song {
            base: "迷鸟".into(),
            name: "迷鸟.flac".into(),
            ..Default::default()
        };
        let m = match_song(&s, std::slice::from_ref(&item)).unwrap();
        assert_eq!(m.score, 100);
        s.base = "01. 迷鸟 - 洛天依".into();
        s.meta = Some(Meta {
            ok: true,
            title: "迷鸟".into(),
            ..Default::default()
        });
        let m2 = match_song(&s, &[item]).unwrap();
        assert_eq!(m2.score, 90);
    }

    #[test]
    fn build_index_reuses_unchanged_and_drops_deleted() {
        let dir = std::env::temp_dir().join(format!(
            "tp-rs-lrc-inc-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.lrc"), "[00:00.00]A\n").unwrap();
        std::fs::write(dir.join("b.lrc"), "[00:00.00]B\n").unwrap();
        std::fs::write(dir.join("c.lrc"), "[00:00.00]C\n").unwrap();
        let dirs = vec![dir.to_string_lossy().into_owned()];
        let mut cache = LyricsCache::new();

        // 首次：全部解析
        assert_eq!(cache.build_index(&dirs, false).len(), 3);
        let st = cache.stats();
        assert_eq!((st.files, st.parsed, st.reused), (3, 3, 0));

        // 再跑一次没改动 → 零解析
        assert_eq!(cache.build_index(&dirs, false).len(), 3);
        let st = cache.stats();
        assert_eq!((st.parsed, st.reused), (0, 3), "没改动应全部复用");

        // 改一个（长度也变，避免 mtime 粒度误判）：只解析那 1 个，新内容生效
        std::fs::write(dir.join("b.lrc"), "[00:00.00]B改过\n[00:05.00]第二行\n").unwrap();
        let idx = cache.build_index(&dirs, false);
        let st = cache.stats();
        assert_eq!((st.parsed, st.reused), (1, 2));
        let changed = idx.iter().find(|i| i.stem == "b").unwrap();
        assert_eq!(changed.line_count, 2);

        // 删一个：索引和缓存一起缩
        std::fs::remove_file(dir.join("c.lrc")).unwrap();
        assert_eq!(cache.build_index(&dirs, false).len(), 2);
        let st = cache.stats();
        assert_eq!((st.files, st.reused), (2, 2), "已删文件不再计统计");

        // force：全部重解析
        assert_eq!(cache.build_index(&dirs, true).len(), 2);
        let st = cache.stats();
        assert_eq!((st.parsed, st.reused), (2, 0));

        // 只有头部、没有正文的 lrc 记负缓存：不进索引、下次不重复解析但仍算复用
        std::fs::write(dir.join("d.lrc"), "[ti:只有标题]\n").unwrap();
        assert_eq!(cache.build_index(&dirs, false).len(), 2);
        let st = cache.stats();
        assert_eq!(
            (st.files, st.parsed, st.reused),
            (3, 0, 2),
            "空结果不计数 parsed，但写负缓存"
        );
        assert_eq!(cache.build_index(&dirs, false).len(), 2);
        let st = cache.stats();
        assert_eq!((st.parsed, st.reused), (0, 3));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
