//! 曲目显示名与信息行：纯函数，不读全局状态、不碰磁盘。对齐 Node lib/format.js。

use crate::library::Song;
use crate::ui;
use regex::Regex;
use std::sync::OnceLock;

/// 还没探测到元数据时用的显示名：文件名常是「01. 歌名 - 歌手 - 专辑」，只留歌名。
pub fn display_name(base: &str) -> String {
    let raw = base.trim();
    if raw.is_empty() {
        return String::new();
    }
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"^\s*\d{1,3}\s*[-._、)．\]]\s*").unwrap());
    let t = num_re.replace(raw, "").into_owned();
    static SEP_RE: OnceLock<Regex> = OnceLock::new();
    let sep_re = SEP_RE.get_or_init(|| Regex::new(r"\s*[-–—]\s*").unwrap());
    let parts: Vec<&str> = sep_re
        .split(&t)
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .collect();
    if parts.len() > 1 && !parts[0].is_empty() {
        return parts[0].to_string();
    }
    if t.is_empty() {
        raw.to_string()
    } else {
        t
    }
}

pub fn song_label(s: &Song) -> String {
    if let Some(m) = &s.meta {
        if !m.title.is_empty() {
            return m.title.clone();
        }
    }
    display_name(&s.base)
}

pub fn song_artist(s: &Song) -> String {
    s.meta
        .as_ref()
        .map(|m| m.artist.clone())
        .unwrap_or_default()
}

fn trim_float_one(x: f64) -> String {
    let s = format!("{:.1}", x);
    s.replace(".0", "")
}

pub fn fmt_info(s: &Song) -> String {
    let Some(m) = &s.meta else {
        return String::new();
    };
    if !m.ok {
        return String::new();
    }
    let mut bits: Vec<String> = Vec::new();
    if !m.codec.is_empty() {
        bits.push(m.codec.to_uppercase());
    }
    if m.sample_rate != 0.0 {
        bits.push(format!("{}kHz", trim_float_one(m.sample_rate / 1000.0)));
    }
    if m.channels != 0.0 {
        let c = m.channels;
        if c == 1.0 {
            bits.push("单声道".to_string());
        } else if c == 2.0 {
            bits.push("立体声".to_string());
        } else {
            bits.push(format!("{}ch", c as i64));
        }
    }
    if m.bitrate != 0.0 {
        bits.push(format!("{}kbps", (m.bitrate / 1000.0).round() as i64));
    }
    if s.size != 0 {
        bits.push(ui::fmt_size(s.size as f64));
    }
    bits.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Meta;

    #[test]
    fn display_name_strips_number_and_tail() {
        assert_eq!(display_name("01. 歌名 - 歌手 - 专辑"), "歌名");
        assert_eq!(display_name("02 - 歌名"), "歌名");
        assert_eq!(display_name("03_迷鸟"), "迷鸟");
        assert_eq!(display_name("纯音乐"), "纯音乐");
        assert_eq!(display_name("A – B"), "A");
    }

    #[test]
    fn info_bits_order() {
        let s = Song {
            path: "x".into(),
            base: "x".into(),
            name: "x.flac".into(),
            ext: ".flac".into(),
            rel_dir: String::new(),
            rel_path: "x.flac".into(),
            size: 1024 * 1024 * 3,
            mtime: 0.0,
            meta: Some(Meta {
                ok: true,
                codec: "flac".into(),
                sample_rate: 44100.0,
                channels: 2.0,
                bitrate: 999500.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(fmt_info(&s), "FLAC · 44.1kHz · 立体声 · 1000kbps · 3.0M");
    }

    #[test]
    fn label_prefers_meta_title() {
        let mut s = Song {
            path: "x".into(),
            base: "01. base - artist".into(),
            name: "x.flac".into(),
            ext: ".flac".into(),
            rel_dir: String::new(),
            rel_path: "x.flac".into(),
            size: 0,
            mtime: 0.0,
            meta: None,
            ..Default::default()
        };
        assert_eq!(song_label(&s), "base");
        s.meta = Some(Meta {
            ok: true,
            title: "真正标题".into(),
            ..Default::default()
        });
        assert_eq!(song_label(&s), "真正标题");
    }
}
