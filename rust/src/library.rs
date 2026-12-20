//! 音乐库扫描 + 歌曲/元数据类型。
//! 递归列出音频文件，按路径稳定排序（zh-Hans-CN + 数字自然序，对齐 Node localeCompare），
//! 并记录所属分类文件夹（相对根目录的全路径）。

use icu_collator::options::CollatorOptions;
use icu_collator::preferences::CollationNumericOrdering;
use icu_collator::{CollatorBorrowed, CollatorPreferences};
use icu_locale_core::locale;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::paths;

pub const AUDIO_EXT: &[&str] = &[
    ".mp3", ".flac", ".m4a", ".m4b", ".aac", ".ogg", ".oga", ".opus", ".wav", ".wma", ".ape",
    ".wv", ".tta", ".tak", ".dsf", ".dff", ".aiff", ".aif", ".mp2", ".mka", ".ac3", ".dts", ".mid",
    ".mod", ".xm", ".it", ".s3m",
];

const SKIP_DIR: &[&str] = &[
    "$RECYCLE.BIN",
    "System Volume Information",
    "node_modules",
    ".git",
];

pub fn is_audio(file: &str) -> bool {
    Path::new(file)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .map(|e| AUDIO_EXT.contains(&e.as_str()))
        .unwrap_or(false)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    #[serde(default)]
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub sample_rate: f64,
    #[serde(default)]
    pub channels: f64,
    #[serde(default)]
    pub stream_bitrate: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub bitrate: f64,
    #[serde(default)]
    pub size: f64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub track: String,
    #[serde(default)]
    pub date: String,
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            ok: false,
            error: None,
            codec: String::new(),
            sample_rate: 0.0,
            channels: 0.0,
            stream_bitrate: 0.0,
            duration: 0.0,
            bitrate: 0.0,
            size: 0.0,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            track: String::new(),
            date: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub path: String,
    pub base: String,
    pub name: String,
    pub ext: String,
    pub rel_dir: String,
    pub rel_path: String,
    pub size: u64,
    pub mtime: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyric_url: Option<String>,
    /// 探测失败次数（连续失败 3 次后不再自动重试）；对齐 Node 版 song.metaFail。
    #[serde(skip)]
    pub meta_fail: u32,
    /// 是否已有探测请求在飞（避免同一首歌重复进队）；对齐 Node 版 song.metaPending。
    #[serde(skip)]
    pub meta_pending: bool,
}

impl Default for Song {
    fn default() -> Self {
        Self {
            path: String::new(),
            base: String::new(),
            name: String::new(),
            ext: String::new(),
            rel_dir: String::new(),
            rel_path: String::new(),
            size: 0,
            mtime: 0.0,
            meta: None,
            url: None,
            lyric_url: None,
            meta_fail: 0,
            meta_pending: false,
        }
    }
}

impl Song {
    /// 远程库的歌曲带 url；本地歌曲 url 为 None。
    pub fn is_remote(&self) -> bool {
        self.url.is_some()
    }
}

thread_local! {
    // Collator 内部带 Rc，不是 Send/Sync，只能放线程局部（主线程排序 + 各测试线程各一份）。
    static COLLATOR: RefCell<CollatorBorrowed<'static>> = RefCell::new(build_collator());
}

fn build_collator() -> CollatorBorrowed<'static> {
    let loc = locale!("zh-Hans-CN");
    let mut prefs = CollatorPreferences::from(&loc);
    prefs.numeric_ordering = Some(CollationNumericOrdering::True);
    CollatorBorrowed::try_new(prefs, CollatorOptions::default())
        .expect("built-in zh collation data")
}

/// 等价于 `a.localeCompare(b, 'zh-Hans-CN', { numeric: true })`。
pub fn compare_zh(a: &str, b: &str) -> Ordering {
    COLLATOR.with(|c| c.borrow().compare(a, b))
}

fn walk(dir: &Path, root: &Path, recursive: bool, out: &mut Vec<Song>, depth: usize) {
    if depth > 12 {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let full: PathBuf = dir.join(&name);
        let ft = match e.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if ft.is_dir() {
            if !recursive {
                continue;
            }
            if SKIP_DIR.contains(&name.as_str()) || name.starts_with('.') {
                continue;
            }
            walk(&full, root, recursive, out, depth + 1);
        } else if ft.is_file() && is_audio(&name) {
            let st = match std::fs::metadata(&full) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let full_str = full.to_string_lossy().into_owned();
            let mtime = st
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64() * 1000.0)
                .unwrap_or(0.0);
            let rel_path = full
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| full_str.clone());
            let rel_dir = Path::new(&rel_path)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let stem = Path::new(&name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ext = Path::new(&name)
                .extension()
                .map(|s| format!(".{}", s.to_string_lossy().to_lowercase()))
                .unwrap_or_default();
            out.push(Song {
                path: full_str,
                base: stem,
                name,
                ext,
                rel_dir,
                rel_path,
                size: st.len(),
                mtime,
                meta: None,
                url: None,
                lyric_url: None,
                ..Default::default()
            });
        }
    }
}

/// 扫描音乐目录。`recursive=false` 只扫一层。按路径 zh 自然序排序。
pub fn scan(dir: &str, recursive: bool) -> Vec<Song> {
    let root = paths::resolve(dir);
    let mut out = Vec::new();
    walk(&root, &root, recursive, &mut out, 0);
    out.sort_by(|a, b| compare_zh(&a.path, &b.path));
    out
}

/// 多级分类统计（逐条对齐 Node player.js 的 rebuildDirs）：
/// - 根目录直属的歌归入 `(根目录)` 分类，且永远排最前；
/// - 每个分类的 count 是「直属」曲目数，不含子文件夹；
/// - 祖先目录即使直属歌曲为 0 也留在树里；
/// - 排序按路径分段比较（zh-Hans-CN + numeric），父分类排在子分类之前。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirCount {
    pub name: String,
    pub count: usize,
}

pub const ROOT_DIR_NAME: &str = "(根目录)";

pub fn dir_name_of(song: &Song) -> &str {
    if song.rel_dir.is_empty() {
        ROOT_DIR_NAME
    } else {
        &song.rel_dir
    }
}

fn split_dir(name: &str) -> Vec<&str> {
    if name == ROOT_DIR_NAME {
        return Vec::new();
    }
    name.split(std::path::MAIN_SEPARATOR).collect()
}

fn cmp_dir_names(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    if a == ROOT_DIR_NAME {
        return Ordering::Less;
    }
    if b == ROOT_DIR_NAME {
        return Ordering::Greater;
    }
    let pa = split_dir(a);
    let pb = split_dir(b);
    for i in 0..pa.len().min(pb.len()) {
        if pa[i] != pb[i] {
            return compare_zh(pa[i], pb[i]);
        }
    }
    pa.len().cmp(&pb.len())
}

pub fn rebuild_dirs(
    songs: &[Song],
    current_filter: Option<&str>,
) -> (Vec<DirCount>, Option<String>) {
    use std::collections::{HashMap, HashSet};
    let mut counts: HashMap<String, usize> = HashMap::new();
    for s in songs {
        let k = dir_name_of(s).to_string();
        *counts.entry(k).or_insert(0) += 1;
    }
    let mut keys: HashSet<String> = counts.keys().cloned().collect();
    let snapshot: Vec<String> = keys.iter().cloned().collect();
    for k in snapshot {
        let parts = split_dir(&k);
        if k != ROOT_DIR_NAME {
            for i in 1..parts.len() {
                keys.insert(parts[..i].join(&std::path::MAIN_SEPARATOR.to_string()));
            }
        }
    }
    let mut dirs: Vec<DirCount> = keys
        .into_iter()
        .map(|name| {
            let count = counts.get(&name).copied().unwrap_or(0);
            DirCount { name, count }
        })
        .collect();
    dirs.sort_by(|a, b| cmp_dir_names(&a.name, &b.name));
    let mut filter = current_filter.map(|s| s.to_string());
    if let Some(f) = &filter {
        if !dirs.iter().any(|d| d.name == *f) {
            filter = None;
        }
    }
    (dirs, filter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_extensions() {
        assert!(is_audio("a.MP3"));
        assert!(is_audio("x.flac"));
        assert!(!is_audio("x.lrc"));
        assert!(!is_audio("x.txt"));
    }

    #[test]
    fn zh_paths_sorted_like_node() {
        // 拼音顺序：告<勾<故<红
        let mut v = vec!["红尘", "故友", "告死鸟", "勾指起誓"];
        v.sort_by(|a, b| compare_zh(a, b));
        assert_eq!(v, vec!["告死鸟", "勾指起誓", "故友", "红尘"]);
    }

    #[test]
    fn numeric_sorting() {
        let mut v = vec!["02. b", "10. a", "1. c"];
        v.sort_by(|a, b| compare_zh(a, b));
        assert_eq!(v, vec!["1. c", "02. b", "10. a"]);
    }

    #[test]
    fn dirs_have_ancestors_and_direct_counts() {
        let mk = |rel: &str, name: &str| Song {
            path: name.to_string(),
            base: name.to_string(),
            name: name.to_string(),
            ext: ".flac".into(),
            rel_dir: rel.to_string(),
            rel_path: format!("{}/{}", rel, name),
            size: 1,
            mtime: 1.0,
            ..Default::default()
        };
        let songs = vec![
            mk(r"中V\眠", "a"),
            mk(r"中V\眠", "b"),
            mk("中V", "c"),
            mk("日V", "d"),
        ];
        let (dirs, f) = rebuild_dirs(&songs, Some("中V\\眠"));
        let names: Vec<_> = dirs.iter().map(|d| (d.name.as_str(), d.count)).collect();
        assert_eq!(names, vec![("日V", 1), ("中V", 1), ("中V\\眠", 2)]);
        assert_eq!(f.as_deref(), Some("中V\\眠"));
        let (_, f2) = rebuild_dirs(&songs, Some("不存在"));
        assert_eq!(f2, None);
    }
}
