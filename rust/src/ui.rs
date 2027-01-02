//! ANSI 渲染工具：中英混排按显示宽度计算（中文占 2 列），制表符按固定 4 列。
//! 宽度规则逐条对齐 Node 版 lib/ui.js（不是直接用 unicode-width，保证逐帧一致）。

use regex::Regex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

pub const TAB_WIDTH: usize = 4;

/// TUI 是否已接管终端（进入备用屏 → 离开备用屏）。由 `App::start_tui` / `cleanup` 设置。
static TUI_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_tui_active(active: bool) {
    TUI_ACTIVE.store(active, Ordering::Relaxed);
}

pub fn tui_active() -> bool {
    TUI_ACTIVE.load(Ordering::Relaxed)
}

/// 非 TUI 上下文的诊断输出。TUI 接管终端后**绝不能**直接往 stderr 写：
/// 备用屏里光标停在上一帧的末尾，裸写一段文字（尤其带换行）会把整屏顶滚，而差分重绘还按旧坐标覆盖 → 画面错位、
/// 出现残影（例如同时看到新旧两行进度条）。TUI 期间的错误走 `App::say` 的顶部消息；这里在 TUI 期间静默。
pub fn stderr_warn(msg: &str) {
    if !tui_active() {
        eprintln!("{}", msg);
    }
}

pub fn expand_tabs(s: &str) -> String {
    if s.contains('\t') {
        s.replace('\t', &" ".repeat(TAB_WIDTH))
    } else {
        s.to_string()
    }
}

pub fn strip_ansi(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[a-zA-Z]").unwrap());
    re.replace_all(s, "").into_owned()
}

/// Node `charWidth(cp)` 的逐条移植。
pub fn char_width(cp: u32) -> usize {
    // 零宽字符必须排在宽字符判断之前：日文浊点 U+3099/U+309A 落在 CJK 区间里。
    if cp == 0x200b
        || cp == 0x200c
        || cp == 0x200d
        || cp == 0xfeff
        || (0x0300..=0x036f).contains(&cp)
        || (0x1ab0..=0x1aff).contains(&cp)
        || (0x1dc0..=0x1dff).contains(&cp)
        || (0x20d0..=0x20ff).contains(&cp)
        || (0x3099..=0x309a).contains(&cp)
        || (0xfe00..=0xfe0f).contains(&cp)
        || (0xfe20..=0xfe2f).contains(&cp)
    {
        return 0;
    }
    if cp < 32 {
        return 0;
    }
    if (0x1100..=0x115f).contains(&cp)
        || cp == 0x2329
        || cp == 0x232a
        || ((0x2e80..=0xa4cf).contains(&cp) && cp != 0x303f)
        || (0xac00..=0xd7a3).contains(&cp)
        || (0xf900..=0xfaff).contains(&cp)
        || (0xfe30..=0xfe6f).contains(&cp)
        || (0xff00..=0xff60).contains(&cp)
        || (0xffe0..=0xffe6).contains(&cp)
        || (0x1f300..=0x1f64f).contains(&cp)
        || (0x1f650..=0x1f6ff).contains(&cp)
        || (0x1f900..=0x1f9ff).contains(&cp)
        || (0x20000..=0x3fffd).contains(&cp)
    {
        return 2;
    }
    1
}

pub fn width(s: &str) -> usize {
    expand_tabs(s).chars().map(|c| char_width(c as u32)).sum()
}

/// 按显示宽度截断，超出部分用 `…` 表示。
pub fn truncate(s: &str, max: usize, ellipsis: &str) -> String {
    if max == 0 {
        return String::new();
    }
    let str_exp = expand_tabs(s);
    if width(&str_exp) <= max {
        return str_exp;
    }
    let ell_w = width(ellipsis);
    let mut out = String::new();
    let mut w = 0usize;
    for ch in str_exp.chars() {
        let cw = char_width(ch as u32);
        if w + cw + ell_w > max {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push_str(ellipsis);
    out
}

/// 兼容 Node 版 `truncate(str, max)` 默认省略号。
pub fn trunc(s: &str, max: usize) -> String {
    truncate(s, max, "…")
}

pub fn pad_end(s: &str, w: usize) -> String {
    let s = expand_tabs(s);
    let cur = width(&s);
    if cur >= w {
        s
    } else {
        format!("{}{}", s, " ".repeat(w - cur))
    }
}

pub fn pad_start(s: &str, w: usize) -> String {
    let s = expand_tabs(s);
    let cur = width(&s);
    if cur >= w {
        s
    } else {
        format!("{}{}", " ".repeat(w - cur), s)
    }
}

pub fn center(s: &str, w: usize) -> String {
    let s = expand_tabs(s);
    let cur = width(&s);
    if cur >= w {
        return trunc(&s, w);
    }
    let left = (w - cur) / 2;
    format!("{}{}{}", " ".repeat(left), s, " ".repeat(w - cur - left))
}

pub fn fmt_time(sec: f64) -> String {
    let mut sec = sec;
    if !sec.is_finite() || sec < 0.0 {
        sec = 0.0;
    }
    let s = (sec % 60.0).floor() as u32;
    let m = ((sec / 60.0) % 60.0).floor() as u32;
    let h = (sec / 3600.0).floor() as u32;
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

pub fn fmt_size(bytes: f64) -> String {
    if bytes == 0.0 || !bytes.is_finite() {
        return String::new();
    }
    if bytes >= 1024.0f64.powi(3) {
        format!("{:.1}G", bytes / 1024.0f64.powi(3))
    } else if bytes >= 1024.0f64.powi(2) {
        format!("{:.1}M", bytes / 1024.0f64.powi(2))
    } else {
        format!("{}K", (bytes / 1024.0).round() as i64)
    }
}

// ---- 256 色 ----
pub const RESET: &str = "\x1b[0m";
pub const BOLD: &str = "\x1b[1m";
pub const DIM: &str = "\x1b[2m";
pub const REV: &str = "\x1b[7m";
pub fn fg(n: u8) -> String {
    format!("\x1b[38;5;{}m", n)
}
pub fn bg(n: u8) -> String {
    format!("\x1b[48;5;{}m", n)
}
pub const ENTER_ALT: &str = "\x1b[?1049h";
pub const LEAVE_ALT: &str = "\x1b[?1049l";
pub const HIDE_CURSOR: &str = "\x1b[?25l";
pub const SHOW_CURSOR: &str = "\x1b[?25h";
pub const CLEAR: &str = "\x1b[2J";
pub const HOME: &str = "\x1b[H";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_counts_cjk_as_two_and_ansi_as_zero_after_strip() {
        assert_eq!(width("中文ab"), 6);
        assert_eq!(width(&strip_ansi("\x1b[31m红\x1b[0m")), 2);
        assert_eq!(width("\t"), 4);
    }

    #[test]
    fn truncate_respects_display_width() {
        assert_eq!(trunc("中文中文", 5), "中文…");
        assert_eq!(trunc("abc", 5), "abc");
        assert_eq!(truncate("abcdef", 0, "…"), "");
    }

    #[test]
    fn time_and_size() {
        assert_eq!(fmt_time(65.9), "01:05");
        assert_eq!(fmt_time(3661.0), "1:01:01");
        assert_eq!(fmt_time(-1.0), "00:00");
        assert_eq!(fmt_size(0.0), "");
        assert_eq!(fmt_size(1024.0), "1K");
        assert_eq!(fmt_size(1024.0 * 1024.0 * 2.5), "2.5M");
    }

    #[test]
    fn nfd_dakuten_is_zero_width() {
        assert_eq!(width("\u{304b}\u{3099}"), 2);
    }
}
