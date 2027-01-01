//! 均衡器面板：状态推进（`apply_eq` 写回后端 EQ）、开关/关闭面板、↑↓ 选项、←→ ±1 dB、空格总开关、限幅器切换。
//! 均衡器的数据结构与序列化在 `crate::eq`；这里是面板交互，按键分发入口在 keys.rs。

use super::*;

impl App {
    // ---------------- 均衡器 ----------------
    pub fn apply_eq(&mut self) {
        if let Some(b) = &self.backend {
            b.set_eq(&self.state.eq);
        }
        self.state.dirty = true;
    }

    pub fn close_eq_panel(&mut self) {
        self.state.eq_panel = None;
        self.state.dirty = true;
        let patch = config::eq_patch(&self.state.eq);
        self.cfg.save(&patch);
        let msg = if self.state.eq.on {
            "均衡器已开启"
        } else {
            "均衡器已关闭"
        };
        self.say(msg, 1200);
    }

    pub fn adjust_eq_item(&mut self, delta: i32) {
        let items = eq::items();
        let Some(sel) = self.state.eq_panel else {
            return;
        };
        let Some(it) = items.get(sel).cloned() else {
            return;
        };
        if it.kind == EqKind::Limit {
            self.state.eq.limit = !self.state.eq.limit;
            self.apply_eq();
            let msg = format!("限幅器：{}", if self.state.eq.limit { "开" } else { "关" });
            self.say(&msg, 900);
            return;
        }
        let cur = self.state.eq.value_of(&it);
        let g = eq::clamp_gain((cur + delta) as f64);
        if g == cur {
            return;
        }
        match it.kind {
            EqKind::Preamp => self.state.eq.preamp = g,
            EqKind::Band(i) => self.state.eq.gains[i] = g,
            EqKind::Bass => self.state.eq.bass = g,
            EqKind::Treble => self.state.eq.treble = g,
            EqKind::Limit => {}
        }
        self.apply_eq();
        let msg = format!("{} {}{} dB", it.label, if g > 0 { "+" } else { "" }, g);
        self.say(&msg, 900);
    }

    pub fn handle_eq_panel_key(&mut self, buf: &str) {
        let n = eq::items().len();
        let Some(sel) = self.state.eq_panel else {
            return;
        };
        match buf {
            KEY_UP => {
                self.state.eq_panel = Some((sel + n - 1) % n);
                self.state.dirty = true;
            }
            KEY_DOWN => {
                self.state.eq_panel = Some((sel + 1) % n);
                self.state.dirty = true;
            }
            KEY_LEFT => self.adjust_eq_item(-1),
            KEY_RIGHT => self.adjust_eq_item(1),
            " " => {
                self.state.eq.on = !self.state.eq.on;
                self.apply_eq();
            }
            "e" | KEY_ESC | "\r" | "\n" => self.close_eq_panel(),
            _ => {}
        }
    }
}
