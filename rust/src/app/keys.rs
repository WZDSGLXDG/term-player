//! 键盘输入分发：搜索框输入 → 全局键（q / r / l / Esc …）→ 导航键 → 动作键（播放、音量、均衡、歌单…）。
//! 只负责「按键 → App 行为」的映射；行为本身仍在 `app` 模块（play_*、cycle_sidebar、switch_lib…）。
//! 另含输入拆分 `split_keys`（把一坨终端字节拆成单个按键；经 `app::split_keys` 重导出）。

use super::*;

// ---------------- 按键拆分 ----------------
/// 对应 Node `splitKeys`：识别已知方向/翻页序列，吞掉未知 CSI，单独 ESC 保留。
pub fn split_keys(chunk: &str) -> Vec<String> {
    let chars: Vec<char> = chunk.chars().collect();
    let seqs: [&str; 8] = [
        KEY_PGUP, KEY_PGDN, KEY_UP, KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_HOME, KEY_END,
    ];
    let mut keys: Vec<String> = Vec::new();
    let mut i = 0;
    let n = chars.len();
    while i < n {
        if chars[i] == '\x1b' {
            let mut matched = false;
            for sq in seqs.iter() {
                let sc: Vec<char> = sq.chars().collect();
                if i + sc.len() <= n && chars[i..i + sc.len()] == sc[..] {
                    keys.push((*sq).to_string());
                    i += sc.len();
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            if i + 1 < n && chars[i + 1] == '[' {
                let mut j = i + 2;
                while j < n && (chars[j].is_ascii_digit() || chars[j] == ';' || chars[j] == '?') {
                    j += 1;
                }
                i = if j < n { j + 1 } else { j };
                continue;
            }
            keys.push("\x1b".to_string());
            i += 1;
            continue;
        }
        keys.push(chars[i].to_string());
        i += 1;
    }
    keys
}

impl App {
    pub fn handle_search_key(&mut self, buf: &str) {
        if buf == KEY_ENTER {
            self.state.input_mode = false;
            let f = if self.state.filter.is_empty() {
                "（无）".to_string()
            } else {
                self.state.filter.clone()
            };
            self.say(&format!("过滤：{}", f), 1200);
            self.state.dirty = true;
            return;
        }
        if buf == KEY_ESC {
            self.state.input_mode = false;
            self.state.filter.clear();
            self.apply_filter();
            self.state.dirty = true;
            return;
        }
        if buf == "\x7f" || buf == "\u{8}" {
            let mut v: Vec<char> = self.state.filter.chars().collect();
            v.pop();
            self.state.filter = v.into_iter().collect();
            self.apply_filter();
            self.state.dirty = true;
            return;
        }
        if buf.chars().count() == 1 && buf >= " " {
            self.state.filter.push_str(buf);
            self.apply_filter();
            self.state.dirty = true;
        }
    }

    /// 全局键；返回 true 表示已处理。q / Ctrl+C 会触发 quit（设置 exit_code）。
    pub fn handle_global_key(&mut self, buf: &str) -> bool {
        match buf {
            "q" | KEY_CTRL_C => {
                self.quit();
                true
            }
            " " => {
                if self.state.loading {
                    self.say("正在载入，请稍等…", 900);
                    self.state.dirty = true;
                    return true;
                }
                let has_file = self
                    .backend
                    .as_ref()
                    .map(|b| b.file().is_some())
                    .unwrap_or(false);
                if has_file {
                    if let Some(b) = &self.backend {
                        b.toggle();
                    }
                } else if let Some(song) = self.state.view.get(self.state.sel).cloned() {
                    self.start_song(song, 0.0, &LoadOpts::default(), true);
                }
                self.state.dirty = true;
                true
            }
            KEY_ESC => {
                if self.state.playlist_scope.is_some() {
                    self.exit_playlist_scope(true);
                    return true;
                }
                self.state.view_mode = if self.state.view_mode == "list" {
                    "lyrics".to_string()
                } else {
                    "list".to_string()
                };
                self.state.dirty = true;
                true
            }
            _ => false,
        }
    }

    pub fn handle_nav_key(&mut self, buf: &str) -> bool {
        let len = self.state.view.len();
        match buf {
            KEY_UP => {
                self.state.sel = self.state.sel.saturating_sub(1);
                self.state.dirty = true;
                true
            }
            KEY_DOWN => {
                if len > 0 {
                    self.state.sel = (self.state.sel + 1).min(len - 1);
                }
                self.state.dirty = true;
                true
            }
            KEY_RIGHT => {
                self.seek_by(5.0);
                true
            }
            KEY_LEFT => {
                self.seek_by(-5.0);
                true
            }
            KEY_PGUP => {
                self.state.sel = self.state.sel.saturating_sub(10);
                self.state.dirty = true;
                true
            }
            KEY_PGDN => {
                if len > 0 {
                    self.state.sel = (self.state.sel + 10).min(len - 1);
                }
                self.state.dirty = true;
                true
            }
            KEY_HOME => {
                self.state.sel = 0;
                self.state.dirty = true;
                true
            }
            KEY_END => {
                self.state.sel = len.saturating_sub(1);
                self.state.dirty = true;
                true
            }
            _ => false,
        }
    }

    pub fn handle_action_key(&mut self, buf: &str) {
        let len = self.state.view.len();
        match buf {
            "<" | "," => {
                self.change_speed(-1);
                self.save_play_state(false);
            }
            ">" | "." => {
                self.change_speed(1);
                self.save_play_state(false);
            }
            "[" => self.cycle_sidebar(-1),
            "]" => self.cycle_sidebar(1),
            "j" => {
                if len > 0 {
                    self.state.sel = (self.state.sel + 1).min(len - 1);
                }
                self.state.dirty = true;
            }
            "l" | "L" => {
                self.state.view_mode = if self.state.view_mode == "list" {
                    "lyrics".to_string()
                } else {
                    "list".to_string()
                };
                self.save_play_state(true);
                self.state.dirty = true;
            }
            "k" => {
                self.state.sel = self.state.sel.saturating_sub(1);
                self.state.dirty = true;
            }
            "n" => self.play_next(1, false),
            "p" => self.play_next(-1, false),
            "r" => self.switch_lib(),
            "m" => {
                self.cycle_play_mode(1);
            }
            "M" => {
                self.cycle_play_mode(-1);
            }
            "g" => {
                self.state.sel = 0;
                self.state.dirty = true;
            }
            "G" => {
                self.state.sel = len.saturating_sub(1);
                self.state.dirty = true;
            }
            "/" => {
                self.state.input_mode = true;
                self.state.dirty = true;
            }
            "+" | "=" => {
                if let Some(b) = &self.backend {
                    let vol = b.volume();
                    b.set_volume(vol + if vol >= 100.0 { 10.0 } else { 5.0 });
                    let v = b.volume();
                    self.say(&format!("音量 {}%", fmt_vol(v)), 900);
                    self.save_play_state(false);
                }
            }
            "-" | "_" => {
                if let Some(b) = &self.backend {
                    let vol = b.volume();
                    let nv = (vol - if vol > 100.0 { 10.0 } else { 5.0 }).max(0.0);
                    b.set_volume(nv);
                    let v = b.volume();
                    self.say(&format!("音量 {}%", fmt_vol(v)), 900);
                    self.save_play_state(false);
                }
            }
            "e" => {
                if self.backend.is_some() {
                    self.state.eq_panel = Some(0);
                    self.state.dirty = true;
                }
            }
            "\r" | "\n" => {
                if let Some(song) = self.state.view.get(self.state.sel).cloned() {
                    self.start_song(song, 0.0, &LoadOpts::default(), true);
                }
            }
            _ => {}
        }
    }

    pub fn handle_key(&mut self, buf: &str) {
        if self.state.input_mode {
            self.handle_search_key(buf);
            return;
        }
        if self.state.eq_panel.is_some() && buf != "q" && buf != KEY_CTRL_C {
            self.handle_eq_panel_key(buf);
            return;
        }
        if self.handle_global_key(buf) {
            return;
        }
        if self.handle_nav_key(buf) {
            return;
        }
        self.handle_action_key(buf);
    }
}
