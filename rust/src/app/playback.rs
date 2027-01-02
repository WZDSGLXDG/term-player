//! 播放控制：载入/超时/并发守卫、切歌与播放模式、seek、倍速。按键映射在 keys.rs。

use super::*;

impl App {
    // ---------------- 播放 ----------------
    /// 载入超时：远程歌首播要等 share-music 转码，给 30 s；本地歌 4 s 快速失败。
    /// 远程单次超时不算最终失败：`backend::load` 会在同一代内自动重发 loadfile 重试（最多 3 次）。
    pub fn load_timeout_ms(song: &Song) -> u64 {
        if song.url.is_some() {
            30000
        } else {
            4000
        }
    }

    pub fn play_song(&mut self, song_in: Song, start_sec: f64, load_opts: &LoadOpts, follow: bool) {
        self.load_seq += 1;
        let gen = self.load_seq;
        if let Some(pl) = &self.state.playing {
            if pl.path != song_in.path {
                self.save_play_state(true);
            }
        }
        let mut start = start_sec;
        if start == 0.0 {
            if let Some(r) = &self.state.resume {
                if r.path == song_in.path {
                    start = r.position;
                    self.state.resume = None;
                }
            }
        }
        let mut song = song_in;
        self.state.playing = Some(song.clone());
        self.state.loading = true;
        self.load_started_ms = now_ms();
        self.load_note_at = 0;
        self.state.lrc = None;
        self.state.dirty = true;
        if song.meta.is_none() && song.url.is_none() {
            let m = self.probe.probe(&self.ffprobe, &song.path);
            if m.ok {
                song.meta = Some(m);
                song.meta_fail = 0;
            } else {
                song.meta = None;
                song.meta_fail += 1;
            }
            song.meta_pending = false;
            let meta = song.meta.clone();
            let fails = song.meta_fail;
            self.state.playing = Some(song.clone());
            let path = song.path.clone();
            self.update_song(&path, |s| {
                s.meta = meta.clone();
                s.meta_fail = fails;
                s.meta_pending = false;
            });
        }
        let dur = song.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
        if follow {
            if let Some(vi) = self.state.view.iter().position(|s| s.path == song.path) {
                self.state.sel = vi;
            }
        }
        self.load_lyrics_for(&song);
        let src = song.url.clone().unwrap_or_else(|| song.path.clone());
        let lo = LoadOpts {
            paused: load_opts.paused,
            timeout_ms: Self::load_timeout_ms(&song),
        };
        let be = match &self.backend {
            Some(b) => b.clone(),
            None => {
                if gen == self.load_seq {
                    self.state.loading = false;
                    self.load_started_ms = 0;
                }
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        self.pending_load = Some(rx);
        let stub = self.load_stub.clone();
        thread::spawn(move || {
            let r = match stub {
                Some(f) => f(&src, dur, start, &lo),
                None => be.load(&src, dur, start, &lo),
            };
            let _ = tx.send((gen, r));
        });
    }

    pub fn start_song(&mut self, song: Song, start_sec: f64, load_opts: &LoadOpts, follow: bool) {
        self.play_song(song, start_sec, load_opts, follow);
    }

    /// 处理一次载入结果：只有最新一次发出的载入（gen == load_seq）才能落状态；
    /// 慢的旧载入回来时静默丢弃，避免把后一次切歌的状态改回去。
    pub fn apply_load_result(&mut self, gen: u64, res: Result<(), String>) {
        if gen != self.load_seq {
            return;
        }
        self.state.loading = false;
        if let Err(e) = res {
            let mut why = e;
            let tail = if self.state.backend_name == "mpv" {
                self.backend
                    .as_ref()
                    .map(|b| b.stderr_tail(2000))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if !tail.is_empty() {
                let cut: String = tail.chars().take(110).collect();
                why.push_str(&format!("（mpv: {}）", cut));
            }
            let msg: String = why.chars().take(140).collect();
            self.say(&format!("播放失败：{}", msg), 8000);
        } else if self.state.message.starts_with("正在载入…已等") {
            // 载入成功后别让「已等 Ns」再挂着
            self.state.message.clear();
            self.state.message_at = 0;
            self.state.dirty = true;
        }
    }

    /// 收取后台载入线程的结果；由 `tick` 每帧调用，测试也可直接驱动。
    pub fn poll_load(&mut self) {
        let Some(rx) = &self.pending_load else { return };
        match rx.try_recv() {
            Ok((gen, res)) => {
                self.pending_load = None;
                self.apply_load_result(gen, res);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pending_load = None;
            }
        }
    }

    /// 载入耗时提示：远程首播要等转码/建连，超过 3 秒还没好就每秒把顶栏提示更新成
    /// 「正在载入…已等 Ns」，让慢载入看起来是在等而不是卡住。
    /// 只对经 `play_song` 发起的载入生效（`load_started_ms > 0`），测试里手动置 loading 不会误触发。
    pub fn update_load_note(&mut self, now: u64) {
        if !self.state.loading || self.load_started_ms == 0 {
            return;
        }
        let elapsed = now.saturating_sub(self.load_started_ms);
        if elapsed >= 3000 && now >= self.load_note_at {
            let note = format!("正在载入…已等 {}s", elapsed / 1000);
            self.say(&note, 1300);
            self.load_note_at = now + 1000;
        }
    }

    pub(super) fn poll_events(&mut self) {
        let be = self.backend.clone();
        if let Some(b) = be {
            b.poll_tick();
            let evs = b.take_events();
            for ev in evs {
                match ev {
                    BackendEvent::Ended => {
                        if self.state.view.is_empty() {
                            self.state.dirty = true;
                        } else {
                            self.play_next(1, true);
                        }
                    }
                    BackendEvent::Error(msg) => {
                        let cut: String = msg.chars().take(80).collect();
                        self.say(&format!("播放出错：{}", cut), 5000);
                    }
                }
            }
        }
    }

    /// 收取后台远程库扫描结果（`tick` 每帧调用；测试可直接驱动）。
    pub fn poll_remote(&mut self) {
        let Some(rx) = &self.pending_remote else {
            return;
        };
        match rx.try_recv() {
            Ok(res) => {
                self.pending_remote = None;
                self.state.remote_loading = false;
                self.state.dirty = true;
                match res {
                    Ok(songs) => {
                        self.state.remote_songs = songs;
                        if self.state.playlist_scope.is_some() {
                            // 歌单里的远程条目现在能解析了；顺带把库状态切对（退出歌单后是远程库）
                            if self.state.local_songs.is_empty() && self.state.lib == "local" {
                                self.state.lib = "remote".to_string();
                                self.sync_lib_songs();
                            }
                            let _ = self.reload_scope_songs();
                            if self.remote_announce {
                                self.switch_lib();
                            }
                        } else {
                            if self.state.lib == "remote"
                                || (self.state.local_songs.is_empty()
                                    && self.state.songs.is_empty())
                            {
                                self.state.lib = "remote".to_string();
                                self.sync_lib_songs();
                                self.rebuild_dirs();
                                self.apply_filter();
                                self.state.sel = 0;
                                let n = self.state.remote_songs.len();
                                self.say(&format!("已连上远程库（{} 首）", n), 3000);
                            }
                            if self.remote_announce {
                                self.switch_lib();
                            }
                        }
                    }
                    Err(e) => {
                        // 不能 eprintln：TUI 已接管终端时裸写 stderr 会顶滚备用屏、留下进度条/列表残影。
                        // 启动时的静默预取失败也显示在顶部消息行（短一点），让用户知道为什么远程库没出来。
                        let ms = if self.remote_announce { 5000 } else { 3000 };
                        self.say(&format!("连不上远程库：{}", e), ms);
                    }
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pending_remote = None;
                self.state.remote_loading = false;
                self.state.dirty = true;
            }
        }
    }

    /// 收取后台远程歌词结果（`tick` 每帧调用；测试可直接驱动）。
    pub fn poll_lyrics(&mut self) {
        let mut i = 0;
        while i < self.pending_lyrics.len() {
            match self.pending_lyrics[i].2.try_recv() {
                Ok(res) => {
                    let (path, name, _) = self.pending_lyrics.remove(i);
                    self.on_lyrics_fetched(&path, &name, res);
                }
                Err(TryRecvError::Empty) => i += 1,
                Err(TryRecvError::Disconnected) => {
                    self.pending_lyrics.remove(i);
                }
            }
        }
    }

    // ---------------- 播放模式 ----------------
    pub fn next_play_mode_id(id: &str, dir: i32) -> String {
        let i = PLAY_MODES
            .iter()
            .position(|(m, _)| *m == id)
            .map(|x| x as i32)
            .unwrap_or(0);
        let len = PLAY_MODES.len() as i32;
        let j = (i + dir + len).rem_euclid(len);
        PLAY_MODES[j as usize].0.to_string()
    }

    pub fn play_mode_info(&self) -> (&'static str, &'static str) {
        PLAY_MODES
            .iter()
            .find(|(id, _)| *id == self.state.play_mode)
            .copied()
            .unwrap_or(PLAY_MODES[0])
    }

    pub fn cycle_play_mode(&mut self, dir: i32) -> (&'static str, &'static str) {
        self.state.play_mode = Self::next_play_mode_id(&self.state.play_mode, dir);
        self.state.shuffle_deck = Vec::new();
        let mut patch = Map::new();
        patch.insert(
            "playMode".into(),
            Value::String(self.state.play_mode.clone()),
        );
        self.cfg.save(&patch);
        let info = self.play_mode_info();
        let msg = format!(
            "播放模式：{}{}",
            info.1,
            if info.0 == "one" {
                "（播完重播这首）"
            } else {
                ""
            }
        );
        self.say(&msg, 1600);
        self.state.dirty = true;
        info
    }

    /// 洗牌：当前这首压到牌堆最底。用简单 LCG 取随机数（无额外依赖）。
    pub fn refill_shuffle_deck(&mut self, cur: i32) -> Vec<usize> {
        let n = self.state.view.len();
        let mut deck: Vec<usize> = (0..n).collect();
        let mut seed = now_ms()
            .wrapping_mul(6364136223846793005)
            .wrapping_add((std::process::id() as u64).wrapping_mul(1442695040888963407))
            | 1;
        let mut next_rand = |bound: u64| -> u64 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % bound.max(1)
        };
        for i in (1..n).rev() {
            let j = next_rand((i + 1) as u64) as usize;
            deck.swap(i, j);
        }
        if cur >= 0 {
            let c = cur as usize;
            if let Some(k) = deck.iter().position(|x| *x == c) {
                deck.remove(k);
                deck.push(c);
            }
        }
        self.state.shuffle_deck = deck.clone();
        deck
    }

    pub fn next_index(&mut self, delta: i32, from_end: bool) -> i32 {
        let n = self.state.view.len();
        if n == 0 {
            return -1;
        }
        let mut cur = self
            .state
            .playing
            .as_ref()
            .and_then(|p| self.state.view.iter().position(|s| s.path == p.path))
            .map(|x| x as i32)
            .unwrap_or(-1);
        if cur < 0 {
            cur = self.state.sel as i32;
        }
        let mode = self.state.play_mode.clone();
        if mode == "one" && from_end {
            return cur;
        }
        if mode == "shuffle" {
            if self.state.shuffle_deck.is_empty() {
                self.refill_shuffle_deck(cur);
            }
            if n == 1 {
                return 0;
            }
            for _ in 0..3 {
                let Some(pick) = self.state.shuffle_deck.pop() else {
                    break;
                };
                if pick as i32 != cur {
                    return pick as i32;
                }
            }
            return cur;
        }
        let next = cur + delta;
        if next < 0 {
            return (n - 1) as i32;
        }
        if next >= n as i32 {
            return 0;
        }
        next
    }

    pub fn play_next(&mut self, delta: i32, from_end: bool) {
        if self.state.view.is_empty() {
            return;
        }
        let i = self.next_index(delta, from_end);
        if i < 0 {
            self.say("这个列表里已经没歌可切了", 2000);
            self.state.dirty = true;
            return;
        }
        let Some(song) = self.state.view.get(i as usize).cloned() else {
            return;
        };
        self.start_song(song, 0.0, &LoadOpts::default(), !from_end);
    }

    // ---------------- 按键 ----------------
    pub fn seek_by(&mut self, delta: f64) {
        let Some(b) = &self.backend else { return };
        if b.file().is_none() {
            return;
        }
        let dur = b.duration();
        let cur = b.position();
        let target = if dur > 0.0 {
            (cur + delta).clamp(0.0, dur - 0.1)
        } else {
            (cur + delta).max(0.0)
        };
        b.seek(target);
        let msg = format!(
            "{} {}s",
            if delta > 0.0 { "快进" } else { "快退" },
            delta.abs()
        );
        self.say(&msg, 900);
    }

    pub fn change_speed(&mut self, dir: i32) {
        let Some(b) = self.backend.clone() else {
            self.say("当前后端不支持倍速（需要 mpv / mpv.net）", 2600);
            return;
        };
        let cur = b.speed();
        let cur = if cur == 0.0 { 1.0 } else { cur };
        let mut i = SPEEDS
            .iter()
            .position(|s| (*s - cur).abs() < 0.01)
            .unwrap_or_else(|| SPEEDS.iter().position(|s| *s == 1.0).unwrap_or(0))
            as i32;
        i = (i + dir).clamp(0, SPEEDS.len() as i32 - 1);
        let v = b.set_speed(SPEEDS[i as usize]);
        self.state.speed = v;
        let msg = if v == 1.0 {
            "恢复正常速度".to_string()
        } else {
            format!("倍速 {}x", v)
        };
        self.say(&msg, 1200);
    }
}
