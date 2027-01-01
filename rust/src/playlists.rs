//! 歌单：外部维护的 `.m3u8` 文件的读取、解析与「条目 → 歌曲」解析（**程序只读，不写歌单文件**）。
//!
//! 设计（2027-01-01 改回纯外部配置）：
//! - 歌单就是 `<配置目录>/playlists/` 下的 `.m3u8` 文件，文件名（不含扩展名）即歌单名；
//!   新建 / 改名 / 删除 / 增删歌曲都在程序外直接改这些文件（记事本、其它播放器都行）；
//! - 文件是标准 m3u8：`#EXTM3U` + 每首 `#EXTINF:-1,<显示名>` + 一行位置；
//! - 本地歌写绝对路径（别的播放器也能打开）；远程库的歌写 `tp://remote/<百分号编码的相对路径>`；
//! - 读取时宽容：BOM / UTF-16LE、相对路径（相对 m3u8 所在目录或本地曲库根）、
//!   只写文件名的老 m3u8（唯一同名匹配）都能对上；
//! - 找不到的条目不会丢：保留原文，只是解析时跳过并计入 `missing`。

use std::path::{Path, PathBuf};

use crate::library::Song;
use crate::paths;

pub const EXT: &str = "m3u8";
/// 远程条目在 m3u8 里的位置前缀；后面的部分是对 `Song.rel_path` 的百分号编码（保留 `/`）。
pub const REMOTE_PREFIX: &str = "tp://remote/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Local,
    Remote,
}

/// m3u8 里的一条（一首歌）。`location` 是写回文件的那一行原文。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub location: String,
    pub display: String,
    pub kind: EntryKind,
}

#[derive(Clone, Debug)]
pub struct Playlist {
    /// 文件主名（不含 `.m3u8`），同时作为显示名
    pub name: String,
    pub file: PathBuf,
    pub entries: Vec<Entry>,
}

/// 解析结果：按条目顺序给出能播放的歌，以及找不到的条目数。
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    pub songs: Vec<Song>,
    pub missing: usize,
}

/// 歌单目录：与 config.json 同级的 `playlists/`。
pub fn playlists_dir(config_path: &Path) -> PathBuf {
    let base = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    base.join("playlists")
}

// ---------------- 百分号编码（远程相对路径） ----------------

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 只保留 unreserved + `/`（路径分隔）原样，其余按 UTF-8 字节 `%XX`。
pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for &b in s.as_bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/');
        if keep {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------- 位置 / 显示名 ----------------

fn slashes(s: &str) -> String {
    s.replace('\\', "/")
}

/// 比较两个相对路径：Windows 下大小写不敏感（与服务端文件系统一致）。
fn rel_eq(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// 根据一行位置猜一个显示名（没有 `#EXTINF` 时用）：取文件名去掉扩展名。
fn fallback_display(location: &str) -> String {
    let raw = if let Some(rest) = location.strip_prefix(REMOTE_PREFIX) {
        percent_decode(rest)
    } else {
        location.to_string()
    };
    let s = slashes(&raw);
    let s = s.trim_end_matches('/');
    let file = s.rsplit('/').next().unwrap_or(s);
    let stem = file.rsplit_once('.').map(|(a, _)| a).unwrap_or(file);
    if stem.is_empty() {
        location.to_string()
    } else {
        stem.to_string()
    }
}

// ---------------- m3u8 解析 / 生成 ----------------

fn clean_display(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_string()
}

/// 解码 m3u8 字节：支持 UTF-8（有/无 BOM）与 UTF-16LE（带 BOM，Windows 2000 时代播放器常见）。
pub fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

pub fn parse_m3u8(text: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut pending: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if let Some(rest) = line.strip_prefix("#EXTINF:") {
                // `#EXTINF:<秒数>,<显示名>`；没有逗号的少见写法就整段当显示名
                let d = match rest.split_once(',') {
                    Some((_, d)) => clean_display(d),
                    None => clean_display(rest),
                };
                if !d.is_empty() {
                    pending = Some(d);
                }
            }
            continue;
        }
        let kind = if line.starts_with(REMOTE_PREFIX) {
            EntryKind::Remote
        } else {
            EntryKind::Local
        };
        let display = pending.take().unwrap_or_else(|| fallback_display(line));
        entries.push(Entry {
            location: line.to_string(),
            display,
            kind,
        });
    }
    entries
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("读歌单失败：{}（{}）", path.display(), e))?;
    Ok(decode_text(&bytes))
}

pub fn read_file(path: &Path) -> Result<Vec<Entry>, String> {
    Ok(parse_m3u8(&read_text(path)?))
}

// ---------------- 文件枚举 ----------------

pub fn list_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|x| x.to_str())
                    .map(|x| x.eq_ignore_ascii_case(EXT))
                    .unwrap_or(false)
        })
        .collect();
    files.sort_by(|a, b| {
        let an = a
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let bn = b
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        an.cmp(&bn)
    });
    files
}

/// 读取目录下全部歌单（按名字排序）。读坏的文件也列出来，条目按空处理，不拖垮其它歌单。
pub fn load_all(dir: &Path) -> Vec<Playlist> {
    let mut out = Vec::new();
    for file in list_files(dir) {
        let name = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let entries = read_file(&file).unwrap_or_default();
        out.push(Playlist {
            name,
            file,
            entries,
        });
    }
    out
}

// ---------------- 条目 → 歌曲 ----------------

fn normalize_rel_path(s: &str) -> String {
    let mut t = slashes(s.trim());
    while let Some(x) = t.strip_prefix("./") {
        t = x.to_string();
    }
    t.trim_start_matches('/').to_string()
}

fn file_name_of(loc: &str) -> String {
    let raw = if let Some(rest) = loc.strip_prefix(REMOTE_PREFIX) {
        percent_decode(rest)
    } else {
        loc.to_string()
    };
    let s = slashes(raw.trim_end_matches(['\\', '/']));
    s.rsplit('/').next().unwrap_or("").to_string()
}

fn match_local<'a>(
    entry: &Entry,
    local_songs: &'a [Song],
    playlist_dir: &Path,
    local_root: Option<&str>,
) -> Option<&'a Song> {
    let loc = entry.location.trim();
    if loc.is_empty() {
        return None;
    }
    let pb = PathBuf::from(loc);
    let pl_dir_s = playlist_dir.to_string_lossy().into_owned();

    // 1) 按绝对路径匹配
    let mut path_candidates: Vec<String> = Vec::new();
    if pb.is_absolute() {
        path_candidates.push(path_key_of_path(loc));
    } else {
        path_candidates.push(path_key_of_path(&format!(
            "{}{}{}",
            pl_dir_s,
            std::path::MAIN_SEPARATOR,
            loc
        )));
        if let Some(root) = local_root {
            path_candidates.push(path_key_of_path(&format!(
                "{}{}{}",
                root,
                std::path::MAIN_SEPARATOR,
                loc
            )));
        }
    }
    let keys: Vec<String> = local_songs
        .iter()
        .map(|s| paths::path_key(&s.path))
        .collect();
    for c in &path_candidates {
        if let Some(i) = keys.iter().position(|k| k == c) {
            return Some(&local_songs[i]);
        }
    }

    // 2) 按相对曲库根的路径匹配（如 m3u8 由别的机器导出/只写相对路径）
    let mut rel_try: Vec<String> = vec![normalize_rel_path(loc)];
    if pb.is_absolute() {
        if let Some(root) = local_root {
            rel_try.push(normalize_rel_path(&paths::relative(root, loc)));
        }
    }
    for want in &rel_try {
        if want.is_empty() {
            continue;
        }
        if let Some(s) = local_songs
            .iter()
            .find(|s| rel_eq(&normalize_rel_path(&s.rel_path), want))
        {
            return Some(s);
        }
    }

    // 3) 唯一文件名兜底（曲库挪了位置、m3u8 里还是旧绝对路径时很有用）
    let fname = file_name_of(loc);
    if !fname.is_empty() {
        let hits: Vec<&Song> = local_songs
            .iter()
            .filter(|s| {
                s.name.eq_ignore_ascii_case(&fname)
                    || file_name_of(&s.path).eq_ignore_ascii_case(&fname)
            })
            .collect();
        if hits.len() == 1 {
            return Some(hits[0]);
        }
    }
    None
}

fn path_key_of_path(p: &str) -> String {
    paths::path_key(p)
}

fn match_remote<'a>(entry: &Entry, remote_songs: &'a [Song]) -> Option<&'a Song> {
    let rest = entry.location.trim().strip_prefix(REMOTE_PREFIX)?;
    let rel = normalize_rel_path(&percent_decode(rest));
    if rel.is_empty() {
        return None;
    }
    if let Some(s) = remote_songs
        .iter()
        .find(|s| rel_eq(&normalize_rel_path(&s.rel_path), &rel))
    {
        return Some(s);
    }
    // 唯一文件名兜底
    let fname = file_name_of(&entry.location);
    let hits: Vec<&Song> = remote_songs
        .iter()
        .filter(|s| s.name.eq_ignore_ascii_case(&fname))
        .collect();
    if hits.len() == 1 {
        return Some(hits[0]);
    }
    None
}

/// 把条目解析成歌曲：本地条目匹配 `local_songs`，远程条目匹配 `remote_songs`。
/// `playlist_dir` 用于相对路径；`local_root` 是本地曲库根（用于相对路径 / 旧绝对路径的回退）。
pub fn resolve(
    entries: &[Entry],
    local_songs: &[Song],
    remote_songs: &[Song],
    playlist_dir: &Path,
    local_root: Option<&str>,
) -> Resolved {
    let mut res = Resolved::default();
    for e in entries {
        let hit = match e.kind {
            EntryKind::Remote => match_remote(e, remote_songs).cloned(),
            EntryKind::Local => match_local(e, local_songs, playlist_dir, local_root).cloned(),
        };
        match hit {
            Some(song) => res.songs.push(song),
            None => res.missing += 1,
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Song;

    fn song(path: &str, rel: &str, name: &str) -> Song {
        Song {
            path: path.to_string(),
            base: name
                .rsplit_once('.')
                .map(|(a, _)| a)
                .unwrap_or(name)
                .to_string(),
            name: name.to_string(),
            rel_path: rel.to_string(),
            ..Default::default()
        }
    }

    fn remote_song(rel: &str) -> Song {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        Song {
            path: format!("remote:/{}", rel),
            base: name
                .rsplit_once('.')
                .map(|(a, _)| a)
                .unwrap_or(name)
                .to_string(),
            name: name.to_string(),
            rel_path: rel.to_string(),
            url: Some("http://x/media?path=a".to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn parse_ignores_comments_and_reads_extinf() {
        let txt = "\u{feff}#EXTM3U\r\n#PLAYLIST:我的列表\r\n#EXTINF:-1,洛天依 - 迷鸟\r\nD:\\glx\\Music\\迷鸟.mp3\r\n\r\n# 注释\r\nD:\\glx\\Music\\带歌词.mp3\r\n";
        let es = parse_m3u8(txt);
        assert_eq!(es.len(), 2);
        assert_eq!(es[0].display, "洛天依 - 迷鸟");
        assert_eq!(es[0].location, "D:\\glx\\Music\\迷鸟.mp3");
        assert_eq!(es[0].kind, EntryKind::Local);
        assert_eq!(es[1].display, "带歌词");
        assert_eq!(es[1].location, "D:\\glx\\Music\\带歌词.mp3");
    }

    #[test]
    fn remote_prefix_and_percent_decoding() {
        let rem = remote_song("中V/眠/b c%20.flac");
        let loc = format!(
            "{}{}",
            REMOTE_PREFIX,
            percent_encode(&slashes(&rem.rel_path))
        );
        assert!(loc.starts_with(REMOTE_PREFIX));
        let es = parse_m3u8(&format!("#EXTM3U\n#EXTINF:-1,远程歌\n{}\n", loc));
        assert_eq!(es.len(), 1);
        assert_eq!(es[0].kind, EntryKind::Remote);
        assert_eq!(es[0].display, "远程歌");
        let r = resolve(
            &es,
            &[],
            std::slice::from_ref(&rem),
            &std::env::temp_dir(),
            None,
        );
        assert_eq!(r.songs.len(), 1);
        assert_eq!(r.songs[0].rel_path, "中V/眠/b c%20.flac");
        assert_eq!(r.missing, 0);
        // 编解码可逆
        assert_eq!(
            percent_decode(&percent_encode("中V/眠/a b%c.flac")),
            "中V/眠/a b%c.flac"
        );
    }

    #[test]
    fn decode_utf16le_and_utf8bom() {
        let src = "#EXTM3U\n#EXTINF:-1,迷鸟\nD:\\m\\迷鸟.mp3\n";
        let mut u16bytes: Vec<u8> = vec![0xFF, 0xFE];
        for u in src.encode_utf16() {
            u16bytes.extend_from_slice(&u.to_le_bytes());
        }
        let es = parse_m3u8(&decode_text(&u16bytes));
        assert_eq!(es.len(), 1);
        assert_eq!(es[0].display, "迷鸟");
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(src.as_bytes());
        let es2 = parse_m3u8(&decode_text(&bom));
        assert_eq!(es2.len(), 1);
    }

    #[test]
    fn resolve_local_absolute_relative_basename_and_missing() {
        let dir = std::env::temp_dir().join(format!(
            "tp-pl-test-{}-{}",
            std::process::id(),
            crate::config::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let songs = vec![
            song(
                "D:\\Music\\中V\\眠\\迷鸟.mp3",
                "中V\\眠\\迷鸟.mp3",
                "迷鸟.mp3",
            ),
            song("D:\\Music\\日V\\a.mp3", "日V\\a.mp3", "a.mp3"),
        ];
        let root: &str = "D:\\Music";
        let pdir = dir.join("playlists");
        // 绝对路径 + 相对曲库根 + 只写文件名 + 找不到的
        let es = vec![
            Entry {
                location: "D:\\Music\\中V\\眠\\迷鸟.mp3".into(),
                display: "x".into(),
                kind: EntryKind::Local,
            },
            Entry {
                location: "日V/a.mp3".into(),
                display: "y".into(),
                kind: EntryKind::Local,
            },
            Entry {
                location: "a.mp3".into(),
                display: "z".into(),
                kind: EntryKind::Local,
            },
            Entry {
                location: "D:\\Music\\不存在.mp3".into(),
                display: "m".into(),
                kind: EntryKind::Local,
            },
        ];
        let r = resolve(&es, &songs, &[], &pdir, Some(root));
        assert_eq!(r.songs.len(), 3);
        assert_eq!(r.missing, 1);
        assert_eq!(r.songs[0].name, "迷鸟.mp3");
        assert_eq!(r.songs[1].name, "a.mp3");
        assert_eq!(r.songs[2].name, "a.mp3");
        // 旧绝对路径但曲库挪过位置：唯一文件名兜底
        let moved = vec![song(
            "E:\\New\\中V\\眠\\迷鸟.mp3",
            "中V\\眠\\迷鸟.mp3",
            "迷鸟.mp3",
        )];
        let r2 = resolve(&es[..1], &moved, &[], &pdir, Some("E:\\New"));
        assert_eq!(r2.songs.len(), 1);
        // 相对 m3u8 所在目录
        let local_rel = vec![song("E:\\New\\日V\\a.mp3", "日V\\a.mp3", "a.mp3")];
        let r3 = resolve(&es[1..2], &local_rel, &[], &pdir, None);
        assert_eq!(r3.songs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_remote_and_missing_when_library_missing() {
        let dir = std::env::temp_dir();
        let rem = vec![
            remote_song("中V/眠/b c.flac"),
            remote_song("纯音乐/独角.mp3"),
        ];
        let es: Vec<Entry> = ["中V/眠/b c.flac", "纯音乐/独角.mp3"]
            .iter()
            .map(|rel| Entry {
                location: format!("{}{}", REMOTE_PREFIX, percent_encode(rel)),
                display: rel.to_string(),
                kind: EntryKind::Remote,
            })
            .collect();
        let r = resolve(&es, &[], &rem, &dir, None);
        assert_eq!(r.songs.len(), 2);
        assert_eq!(r.songs[0].rel_path, "中V/眠/b c.flac");
        assert_eq!(r.songs[1].name, "独角.mp3");
        // 远程库还没加载 → 记 missing，不丢条目
        let r2 = resolve(&es, &[], &[], &dir, None);
        assert_eq!(r2.songs.len(), 0);
        assert_eq!(r2.missing, 2);
    }

    #[test]
    fn load_all_reads_external_m3u8_files_read_only() {
        let dir = std::env::temp_dir().join(format!(
            "tp-pl-read-{}-{}",
            std::process::id(),
            crate::config::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let b = dir.join("playlists");
        std::fs::create_dir_all(&b).unwrap();
        // 歌单由用户在程序外写好（这里直接写文件）；程序只读
        std::fs::write(
            b.join("通勤.m3u8"),
            "#EXTM3U\n#EXTINF:-1,迷鸟\nD:\\m\\迷鸟.mp3\n",
        )
        .unwrap();
        std::fs::write(b.join("深夜.m3u8"), "#EXTM3U\n").unwrap();
        std::fs::write(b.join("备注.txt"), "不是歌单").unwrap();
        let all = load_all(&b);
        assert_eq!(
            all.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
            vec!["深夜".to_string(), "通勤".to_string()],
            "按名字排序，只认 .m3u8"
        );
        assert_eq!(all[1].entries.len(), 1);
        assert_eq!(all[1].entries[0].display, "迷鸟");
        assert_eq!(all[1].entries[0].location, "D:\\m\\迷鸟.mp3");
        assert!(all[0].entries.is_empty());
        // 读前后文件内容不变（程序不写歌单文件）
        assert_eq!(
            std::fs::read_to_string(b.join("通勤.m3u8")).unwrap(),
            "#EXTM3U\n#EXTINF:-1,迷鸟\nD:\\m\\迷鸟.mp3\n"
        );
        assert!(load_all(&dir.join("不存在")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
