//! 主循环与终端生命周期：每帧 `tick`（收后台结果、推进状态、按需渲染）、`render_frame`（差分输出）、
//! 渲染查询转发（render_help/help_items/progress_*/playback_view/…）、`cleanup`/`quit` 与 `start_tui`。
//! 纯渲染算法在 render.rs；这里负责把 App 的状态接到终端上。

use super::*;

impl App {
    // ---------------- 主循环 ----------------
    pub fn tick(&mut self, cols: usize, rows: usize) {
        // 退出后（quit/cleanup 已离开备用屏）绝不能再渲染一帧：那会把进度条画回主屏，
        // 留在 shell 提示符上面（`q` 恰好落在 50ms tick 窗口时会触发）。
        if self.cleaned || self.exit_code.is_some() {
            return;
        }
        let now = now_ms();
        self.cols = cols;
        self.rows = rows;
        self.poll_events();
        self.poll_load();
        self.poll_remote();
        self.poll_lyrics();

        self.update_load_note(now);

        let playing = self
            .backend
            .as_ref()
            .map(|b| b.state() == "playing")
            .unwrap_or(false);
        let msg_alive = !self.state.message.is_empty() && now < self.state.message_at;
        if self.state.dirty
            || playing
            || self.state.loading
            || msg_alive
            || now.saturating_sub(self.last_idle_render) > 1000
        {
            if !self.state.dirty && !playing && !self.state.loading && !msg_alive {
                self.last_idle_render = now;
            }
            self.render_frame(now);
        }
        // 歌词索引还没建：等这一帧画完再建
        if !self.state.lyrics_ready && !self.lyrics_building && self.opts.dir.is_some() {
            self.lyrics_building = true;
            self.rebuild_lyrics_index();
            if let Some(s) = self.state.playing.clone() {
                self.load_lyrics_for(&s);
            }
            self.lyrics_building = false;
        }
        if now.saturating_sub(self.last_meta_kick) > 500 {
            self.last_meta_kick = now;
            self.kick_meta(rows);
        }
        // 文件监视：轮询代替 fs.watch（跨平台一致，也便于在测试里驱动）
        if self.opts.dir.is_some() && now.saturating_sub(self.last_fs_poll) >= 800 {
            self.last_fs_poll = now;
            let before = self.state.songs.len();
            if self.rescan(true) {
                let after = self.state.songs.len();
                if after != before {
                    self.say(&format!("库已更新：{} → {} 首", before, after), 2000);
                }
            }
        }
        if !self.lrc_dirs.is_empty() && now.saturating_sub(self.last_lrc_poll) >= 1200 {
            self.last_lrc_poll = now;
            let items = self.lyrics_cache.build_index(&self.lrc_dirs, false);
            let st = self.lyrics_cache.stats();
            let changed = st.parsed > 0;
            let n = items.len();
            if changed || n != self.state.lyrics_index.len() {
                self.state.lyrics_index = items;
                self.state.lyrics_ready = true;
                if let Some(s) = self.state.playing.clone() {
                    self.load_lyrics_for(&s);
                }
                self.say(&format!("歌词库已更新：{} 个", n), 1500);
            }
        }
        self.save_play_state(false);
    }

    pub fn render_frame(&mut self, now: u64) {
        if self.cleaned {
            return;
        }
        let playback = self.playback_view();
        let frame = render::render_lines(
            &self.state,
            playback.as_ref(),
            &self.opts,
            self.cols,
            self.rows,
            now,
        );
        let mut out = std::io::stdout().lock();
        let full = self.full_redraw;
        let res = render::draw_frame(&mut out, &frame.lines, full, &mut self.last_frame);
        self.full_redraw = false;
        if res.is_err() {
            if !self.render_error_logged {
                self.render_error_logged = true;
                U::stderr_warn(&format!("渲染出错: {:?}", res.err()));
            }
        } else {
            self.render_error_logged = false;
        }
        if self.state.input_mode && frame.cursor_col > 0 {
            let _ = write!(
                out,
                "\x1b[{};{}H{}",
                self.rows,
                frame.cursor_col,
                U::SHOW_CURSOR
            );
            self.cursor_shown = true;
        } else if self.cursor_shown {
            let _ = write!(out, "{}", U::HIDE_CURSOR);
            self.cursor_shown = false;
        }
        let _ = out.flush();
        self.state.dirty = false;
    }

    /// 兼容 Node 测试里直接调 render/helpItems 的需求。
    pub fn render_help(&self, cols: usize) -> (String, usize) {
        render::render_help(&self.state, cols)
    }

    pub fn help_items(&self) -> Vec<(String, String)> {
        render::help_items(&self.state)
    }

    pub fn progress_bar(&self, pos: f64, dur: f64, w: usize) -> String {
        render::progress_bar(pos, dur, w, now_ms())
    }

    pub fn progress_line(&self, cols: usize) -> String {
        let playback = self.playback_view();
        let (pos, dur) = match &playback {
            Some(p) => (p.pos, p.dur),
            None => (0.0, 0.0),
        };
        render::progress_line(
            &self.state,
            playback.as_ref(),
            &self.opts,
            cols,
            pos,
            dur,
            now_ms(),
        )
    }

    /// 把当前后端读成一份渲染用快照：渲染层只拿这份纯数据，不再接触 `MpvBackend`。
    pub fn playback_view(&self) -> Option<PlaybackView> {
        let b = self.backend.as_deref()?;
        Some(PlaybackView {
            state: b.state(),
            speed: b.speed(),
            volume: b.volume(),
            pos: b.position(),
            dur: b.duration(),
        })
    }

    pub fn current_lrc_index(&self, pos: f64) -> i32 {
        render::current_lrc_index(self.state.lrc.as_ref(), pos)
    }

    pub fn reset_frame(&mut self) {
        self.last_frame.clear();
        self.cursor_shown = false;
        self.state.dirty = true;
    }

    pub fn set_full_redraw(&mut self, v: bool) {
        self.full_redraw = v;
    }

    // ---------------- 退出 ----------------
    pub fn cleanup(&mut self) {
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        if let Some(b) = &self.backend {
            b.dispose();
        }
        self.probe.flush_now();
        if self.tui_active {
            let _ = crossterm::terminal::disable_raw_mode();
            let mut out = std::io::stdout();
            let _ = write!(out, "{}{}", U::SHOW_CURSOR, U::LEAVE_ALT);
            let _ = out.flush();
        }
        U::set_tui_active(false);
    }

    pub fn quit(&mut self) {
        self.save_play_state(true);
        self.cleanup();
        self.exit_code = Some(0);
    }

    /// 进入 TUI：接管终端、接键盘、主循环。
    pub fn start_tui(&mut self, rt_index: usize) {
        use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
        // Windows conhost（PowerShell 5.1）默认不解析 ANSI，先开 VT 处理模式。
        #[cfg(windows)]
        let _ = crossterm::ansi_support::supports_ansi();
        self.tui_active = true;
        U::set_tui_active(true);
        {
            let mut out = std::io::stdout();
            let _ = write!(out, "{}{}{}", U::ENTER_ALT, U::HIDE_CURSOR, U::CLEAR);
            let _ = out.flush();
        }
        let _ = crossterm::terminal::enable_raw_mode();
        if let Some((c, r)) = crossterm::terminal::size()
            .ok()
            .map(|(c, r)| (c as usize, r as usize))
        {
            self.cols = c;
            self.rows = r;
        } else {
            self.cols = 100;
            self.rows = 30;
        }
        let song = self
            .state
            .view
            .get(rt_index)
            .or_else(|| self.state.view.first())
            .cloned();
        if let Some(song) = song {
            let lo = LoadOpts {
                paused: true,
                timeout_ms: 0,
            };
            self.start_song(song, self.opts.start, &lo, true);
        }
        self.state.dirty = true;
        let mut last_tick = std::time::Instant::now() - Duration::from_millis(60);
        loop {
            if self.exit_code.is_some() {
                break;
            }
            let timeout = Duration::from_millis(20);
            match event::poll(timeout) {
                Ok(true) => {
                    if let Ok(ev) = event::read() {
                        match ev {
                            Event::Key(k) => {
                                let pressed = k.kind == KeyEventKind::Press
                                    || matches!(k.kind, KeyEventKind::Repeat);
                                if pressed {
                                    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                                    let buf: Option<String> = match k.code {
                                        KeyCode::Char('c') if ctrl => Some(KEY_CTRL_C.to_string()),
                                        KeyCode::Char(c) => {
                                            if ctrl {
                                                None
                                            } else {
                                                Some(c.to_string())
                                            }
                                        }
                                        KeyCode::Enter => Some(KEY_ENTER.to_string()),
                                        KeyCode::Esc => Some(KEY_ESC.to_string()),
                                        KeyCode::Backspace => Some("\x7f".to_string()),
                                        KeyCode::Up => Some(KEY_UP.to_string()),
                                        KeyCode::Down => Some(KEY_DOWN.to_string()),
                                        KeyCode::Right => Some(KEY_RIGHT.to_string()),
                                        KeyCode::Left => Some(KEY_LEFT.to_string()),
                                        KeyCode::Home => Some(KEY_HOME.to_string()),
                                        KeyCode::End => Some(KEY_END.to_string()),
                                        KeyCode::PageUp => Some(KEY_PGUP.to_string()),
                                        KeyCode::PageDown => Some(KEY_PGDN.to_string()),
                                        _ => None,
                                    };
                                    if let Some(b) = buf {
                                        self.handle_key(&b);
                                    }
                                }
                            }
                            Event::Resize(c, r) => {
                                self.cols = c as usize;
                                self.rows = r as usize;
                                self.reset_frame();
                            }
                            _ => {}
                        }
                    }
                }
                Ok(false) => {}
                Err(_) => {
                    break;
                }
            }
            // 按键里可能已经 quit()（cleanup 已发过 LEAVE_ALT）：立刻退出循环，不能再去 tick 渲染。
            if self.exit_code.is_some() {
                break;
            }
            if last_tick.elapsed() >= Duration::from_millis(50) {
                last_tick = std::time::Instant::now();
                self.tick(self.cols, self.rows);
                if self.exit_code.is_some() {
                    break;
                }
            }
        }
    }
}
