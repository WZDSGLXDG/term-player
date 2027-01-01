//! 曲库侧行为：歌单作用域（只读 `.m3u8`）、本地/远程库切换、扫描重扫、分类过滤、元数据队列、歌词加载。
//! 播放控制见 playback.rs，按键分发见 keys.rs；这里的方法都作用在 `App` 的状态上。

use super::*;

impl App {
    // ---------------- 歌单（外部维护的 .m3u8 文件，只读） ----------------
    /// 从 `<配置目录>/playlists/` 重新读取全部 `.m3u8`（程序只读；新增/改名/删除歌单都在程序外改文件）。
    pub fn refresh_playlists(&mut self) {
        self.state.playlists = playlists::load_all(&self.playlists_dir);
        // 作用域歌单被外部删掉/改名 → 安静退回曲库
        if let Some(scope) = self.state.playlist_scope.clone() {
            if !self.state.playlists.iter().any(|p| p.name == scope) {
                self.exit_playlist_scope(false);
            }
        }
        self.state.dirty = true;
    }

    /// 重新按当前歌单的 entries 解析歌曲（本地/远程库变化后都要调）。
    pub(super) fn reload_scope_songs(&mut self) -> usize {
        let Some(scope) = self.state.playlist_scope.clone() else {
            return 0;
        };
        let Some(p) = self
            .state
            .playlists
            .iter()
            .find(|p| p.name == scope)
            .cloned()
        else {
            return 0;
        };
        let r = playlists::resolve(
            &p.entries,
            &self.state.local_songs,
            &self.state.remote_songs,
            &self.playlists_dir,
            self.opts.dir.as_deref(),
        );
        let prev = self.state.view.get(self.state.sel).map(|s| s.path.clone());
        self.playlist_songs = r.songs;
        self.apply_filter();
        if let Some(pp) = prev {
            if let Some(i) = self.state.view.iter().position(|s| s.path == pp) {
                self.state.sel = i;
            }
        }
        r.missing
    }

    /// 进入歌单作用域：`view` 改由该歌单提供，n/p、自动切歌、随机、搜索都沿用现有逻辑。
    pub fn activate_playlist(&mut self, idx: usize) {
        let Some(p) = self.state.playlists.get(idx).cloned() else {
            self.say("没有这个歌单（按 [ ] 切换）", 2000);
            return;
        };
        self.state.playlist_scope = Some(p.name.clone());
        self.state.filter.clear();
        self.state.sel = 0;
        self.state.shuffle_deck.clear();
        let missing = self.reload_scope_songs();
        if let Some(cur) = &self.state.playing {
            if let Some(i) = self.state.view.iter().position(|s| s.path == cur.path) {
                self.state.sel = i;
            }
        }
        let has_remote = p.entries.iter().any(|e| e.kind == EntryKind::Remote);
        if has_remote
            && self.state.remote_songs.is_empty()
            && self.opts.remote.is_some()
            && !self.state.remote_loading
        {
            self.load_remote_library(false);
        }
        let n = self.state.view.len();
        let msg = if missing > 0 {
            format!("歌单「{}」：{} 首（{} 首找不到）", p.name, n, missing)
        } else {
            format!("歌单「{}」：{} 首", p.name, n)
        };
        self.say(&msg, 2500);
        self.state.dirty = true;
    }

    /// 退出歌单作用域，回到当前曲库（保留原来的分类过滤）。
    pub fn exit_playlist_scope(&mut self, announce: bool) {
        if self.state.playlist_scope.take().is_none() {
            return;
        }
        self.playlist_songs.clear();
        self.state.filter.clear();
        self.state.sel = 0;
        self.state.shuffle_deck.clear();
        self.sync_lib_songs();
        self.rebuild_dirs();
        self.apply_filter();
        if announce {
            self.say("已回到曲库", 1500);
        }
        self.state.dirty = true;
    }

    /// 启动时恢复上次所在的歌单（`config.json` 的 `playlist` 字段）。
    /// 歌单已被删/改名就返回 false，安静地留在曲库。
    /// 本地库此时已经扫描完；纯远程条目要等 `poll_remote` 回来后由它再解析一次。
    pub fn restore_playlist_scope(&mut self, name: &str) -> bool {
        let Some(idx) = self.state.playlists.iter().position(|p| p.name == name) else {
            return false;
        };
        self.activate_playlist(idx);
        let n = self.state.view.len();
        self.say(&format!("已恢复上次的歌单「{}」：{} 首", name, n), 2500);
        true
    }

    /// `[` / `]`：在左栏这一列里一路循环——全部 → 分类各节点 → 各歌单 → 全部。
    /// 停在分类 = 曲库视图（该分类）；停在歌单 = 进入歌单作用域。每次切换前重新读一遍歌单文件。
    pub fn cycle_sidebar(&mut self, step: i32) {
        self.refresh_playlists();
        let mut names: Vec<Option<String>> = vec![None];
        for d in &self.state.dirs {
            names.push(Some(d.name.clone()));
        }
        let ncat = names.len();
        let total = ncat + self.state.playlists.len();
        if total <= 1 {
            return;
        }
        let cur = if let Some(scope) = &self.state.playlist_scope {
            self.state
                .playlists
                .iter()
                .position(|p| &p.name == scope)
                .map(|i| ncat + i)
                .unwrap_or(0)
        } else {
            names
                .iter()
                .position(|n| *n == self.state.dir_filter)
                .unwrap_or(0)
        };
        let next = (cur as i32 + step).rem_euclid(total as i32) as usize;
        if next < ncat {
            if self.state.playlist_scope.is_some() {
                self.exit_playlist_scope(false);
            }
            self.state.dir_filter = names[next].clone();
            self.apply_filter();
            let label = self
                .state
                .dir_filter
                .clone()
                .unwrap_or_else(|| "全部".to_string());
            let n = self.state.view.len();
            self.say(&format!("分类：{}（{} 首）", label, n), 1600);
            self.state.dirty = true;
        } else {
            self.activate_playlist(next - ncat);
        }
        self.save_play_state(true);
    }

    // ---------------- 库 ----------------
    /// 对应 Node `resolveLyricDirs`：显式目录 + 曲库 + 父目录下的常见歌词目录，小写去重，只留存在的目录。
    pub fn resolve_lyric_dirs(&self, music_dir: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut add = |p: &str| {
            out.push(paths::resolve(p).to_string_lossy().into_owned());
        };
        for d in &self.opts.lyrics_dirs {
            if !d.trim().is_empty() {
                add(d);
            }
        }
        let music = paths::resolve(music_dir);
        let music_s = music.to_string_lossy().into_owned();
        add(&music_s);
        let parent = music
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let cands = ["lyrics", "Lyrics", "歌词", "歌詞", "lrc", "LRC"];
        for c in cands {
            if let Some(p) = music.join(c).to_str() {
                add(p);
            }
            if !parent.is_empty() {
                if let Some(p) = Path::new(&parent).join(c).to_str() {
                    add(p);
                }
            }
        }
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut uniq: Vec<String> = Vec::new();
        for d in out {
            let key = paths::path_key(&d);
            if seen.insert(key) {
                uniq.push(d);
            }
        }
        uniq.into_iter().filter(|d| Path::new(d).is_dir()).collect()
    }

    pub fn rescan(&mut self, keep_playing: bool) -> bool {
        self.state.scanning = true;
        self.state.dirty = true;
        let list: Vec<Song> = match &self.opts.dir {
            Some(dir) => library::scan(dir, self.opts.recursive),
            None => Vec::new(),
        };
        let prev = self.state.local_songs.clone();
        let same = !prev.is_empty()
            && prev.len() == list.len()
            && list.iter().enumerate().all(|(i, f)| {
                let p = &prev[i];
                p.path == f.path && p.size == f.size && (p.mtime - f.mtime).abs() < 1.0
            });
        if same {
            self.state.scanning = false;
            return false;
        }
        let sel_before = self.state.view.get(self.state.sel).map(|s| s.path.clone());
        let prev_playing = if keep_playing {
            self.state.playing.clone()
        } else {
            None
        };
        let by_path: HashMap<String, Song> =
            prev.iter().map(|s| (s.path.clone(), s.clone())).collect();
        let new_list: Vec<Song> = list
            .into_iter()
            .map(|f| {
                if let Some(old) = by_path.get(&f.path) {
                    if old.size == f.size && (old.mtime - f.mtime).abs() < 1.0 {
                        return old.clone();
                    }
                    self.probe.forget(&f.path);
                }
                f
            })
            .collect();
        self.state.local_songs = new_list;
        if self.state.lib == "local" {
            self.sync_lib_songs();
        }
        if self.state.playlist_scope.is_some() {
            self.reload_scope_songs();
        } else if self.state.lib == "local" {
            self.rebuild_dirs();
            self.apply_filter();
        }
        if let Some(sb) = sel_before {
            if let Some(vi) = self.state.view.iter().position(|s| s.path == sb) {
                self.state.sel = vi;
            }
        }
        if let Some(pp) = prev_playing {
            let alive = self
                .state
                .local_songs
                .iter()
                .find(|s| s.path == pp.path)
                .cloned()
                .or_else(|| {
                    self.state
                        .remote_songs
                        .iter()
                        .find(|s| s.path == pp.path)
                        .cloned()
                });
            if let Some(a) = alive {
                self.state.playing = Some(a);
            } else {
                self.state.playing = None;
                self.state.lrc = None;
                if let Some(b) = &self.backend {
                    b.stop();
                }
                self.say("当前歌曲已被移除", 2500);
            }
        }
        self.state.scanning = false;
        self.state.dirty = true;
        self.kick_meta(self.rows);
        true
    }

    /// 让 `state.songs` 与当前库保持一致：`lib = remote` 用远程列表，否则用本地列表。
    /// 切库、远程库刷新、本地重扫、退出歌单作用域都从这里同步，避免各处各写一份克隆（派生数据只有一个写入口）。
    pub(super) fn sync_lib_songs(&mut self) {
        self.state.songs = if self.state.lib == "remote" {
            self.state.remote_songs.clone()
        } else {
            self.state.local_songs.clone()
        };
    }

    pub fn rebuild_dirs(&mut self) {
        let (dirs, filter) =
            library::rebuild_dirs(&self.state.songs, self.state.dir_filter.as_deref());
        self.state.dirs = dirs;
        self.state.dir_filter = filter;
    }

    pub fn apply_filter(&mut self) {
        let f = self.state.filter.trim().to_lowercase();
        // 歌单作用域：view 来自歌单（保持 m3u8 里的顺序），搜索只在歌单内过滤。
        if self.state.playlist_scope.is_some() {
            let view: Vec<Song> = self
                .playlist_songs
                .iter()
                .filter(|s| f.is_empty() || Self::song_matches(s, &f))
                .cloned()
                .collect();
            self.state.view = view;
            if self.state.sel >= self.state.view.len() {
                self.state.sel = self.state.view.len().saturating_sub(1);
            }
            self.state.shuffle_deck.clear();
            return;
        }
        let base: Vec<Song> = self
            .state
            .songs
            .iter()
            .filter(|s| match &self.state.dir_filter {
                Some(df) => library::dir_name_of(s) == df,
                None => true,
            })
            .cloned()
            .collect();
        let mut view: Vec<Song> = if f.is_empty() {
            base
        } else {
            base.into_iter()
                .filter(|s| Self::song_matches(s, &f))
                .collect()
        };
        let rank: HashMap<String, usize> = self
            .state
            .dirs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.name.clone(), i))
            .collect();
        let len = self.state.dirs.len();
        view.sort_by_key(|s| rank.get(library::dir_name_of(s)).copied().unwrap_or(len));
        self.state.view = view;
        if self.state.sel >= self.state.view.len() {
            self.state.sel = self.state.view.len().saturating_sub(1);
        }
        self.state.shuffle_deck = Vec::new();
    }

    fn song_matches(s: &Song, f: &str) -> bool {
        let album = s.meta.as_ref().map(|m| m.album.clone()).unwrap_or_default();
        let hay = format!("{} {} {} {}", s.base, s.name, song_artist(s), album).to_lowercase();
        hay.contains(f)
    }

    pub fn in_dir(song: &Song, name: &str) -> bool {
        library::dir_name_of(song) == name
    }

    pub fn cycle_dir(&mut self, step: i32) {
        let mut names: Vec<Option<String>> = Vec::new();
        names.push(None);
        for d in &self.state.dirs {
            names.push(Some(d.name.clone()));
        }
        let mut i = names
            .iter()
            .position(|n| *n == self.state.dir_filter)
            .unwrap_or(0) as i32;
        i = (i + step + names.len() as i32).rem_euclid(names.len() as i32);
        self.state.dir_filter = names[i as usize].clone();
        self.apply_filter();
        self.save_play_state(true);
        let cur = self
            .state
            .dir_filter
            .clone()
            .unwrap_or_else(|| "全部".to_string());
        let n = self.state.view.len();
        self.say(&format!("分类：{}（{} 首）", cur, n), 1600);
        self.state.dirty = true;
    }

    // ---------------- 本地/远程库 ----------------
    pub fn load_remote_library(&mut self, announce: bool) -> bool {
        if self.opts.remote.is_none() || self.state.remote_loading {
            return false;
        }
        let Some(base) = self.opts.remote.clone() else {
            return false;
        };
        let token = self.opts.remote_token.clone().unwrap_or_default();
        let mp3 = self.opts.remote_mp3;
        let bitrate = if self.opts.remote_bitrate > 0.0 {
            self.opts.remote_bitrate as u64
        } else {
            0
        };
        self.state.remote_loading = true;
        self.remote_announce = announce;
        let (tx, rx) = mpsc::channel();
        self.pending_remote = Some(rx);
        thread::spawn(move || {
            let sopts = remote::ScanOpts::new(&base, &token, mp3, bitrate);
            let r = remote::scan_list(&sopts);
            let _ = tx.send(r);
        });
        true
    }

    pub fn switch_lib(&mut self) {
        // 在歌单里按 r：先退出歌单作用域，再按原来的逻辑切本地/远程库。
        if self.state.playlist_scope.is_some() {
            self.exit_playlist_scope(false);
        }
        let other = if self.state.lib == "local" {
            "remote"
        } else {
            "local"
        };
        if other == "remote" && self.state.remote_songs.is_empty() {
            if self.opts.remote.is_none() {
                self.say("没有配置远程库（用 tp --set-remote <地址> 设置）", 3000);
                return;
            }
            if self.state.remote_loading {
                self.say("远程库还在连，稍等一下…", 2000);
                return;
            }
            self.say("正在连接远程库…", 0);
            self.load_remote_library(true);
            return;
        }
        if other == "local" && self.state.local_songs.is_empty() {
            self.say("本地库是空的", 2000);
            return;
        }
        self.state.lib = other.to_string();
        self.sync_lib_songs();
        self.state.dir_filter = None;
        self.state.filter.clear();
        self.rebuild_dirs();
        self.apply_filter();
        self.state.sel = 0;
        let n = self.state.songs.len();
        let msg = if other == "remote" {
            format!("已切到远程库（{} 首）", n)
        } else {
            format!("已切回本地库（{} 首）", n)
        };
        self.say(&msg, 2500);
        self.state.dirty = true;
    }

    // ---------------- 元数据 ----------------
    pub fn kick_meta(&mut self, rows: usize) -> usize {
        let rows = if rows == 0 { 24 } else { rows };
        let from = self.state.sel.saturating_sub(6);
        let to = (from + rows + 12).min(self.state.view.len());
        let mut want: Vec<String> = Vec::new();
        if let Some(p) = &self.state.playing {
            if p.meta.is_none() {
                want.push(p.path.clone());
            }
        }
        for s in &self.state.view[from..to] {
            want.push(s.path.clone());
        }
        let mut added = 0;
        for path in want {
            let Some(s) = self.song_by_path(&path).cloned() else {
                continue;
            };
            if s.meta.is_none()
                && !s.meta_pending
                && s.url.is_none()
                && s.meta_fail < 3
                && !self.meta_queue.iter().any(|q| q == &path)
            {
                self.update_song(&path, |x| x.meta_pending = true);
                self.meta_queue.push_back(path);
                added += 1;
            }
        }
        // 队列里还有积压时也要继续泵：以前只在「这一轮新增了项」时才调用 pump，
        // 首轮 3 首之后就再也不动，其余可见行的时长一直停在 --:--（2026-12-23 修）。
        if added > 0 || !self.meta_queue.is_empty() {
            self.pump_meta();
        }
        added
    }

    pub fn pump_meta(&mut self) {
        // 每次最多真正起 3 个 ffprobe（冷缓存时不长时间阻塞界面）；缓存命中不设上限，
        // 一次就把可见范围补齐（元数据缓存通常覆盖整个曲库）。
        let mut ran = 0;
        let mut spawned = 0;
        while ran < 256 && spawned < 3 {
            let Some(path) = self.meta_queue.pop_front() else {
                break;
            };
            ran += 1;
            let spawns_before = self.probe.stats.spawns;
            let m = self.probe.probe(&self.ffprobe, &path);
            if self.probe.stats.spawns > spawns_before {
                spawned += 1;
            }
            let ok = m.ok;
            if ok {
                self.update_song(&path, |s| {
                    s.meta = Some(m.clone());
                    s.meta_fail = 0;
                    s.meta_pending = false;
                });
            } else {
                self.update_song(&path, |s| {
                    s.meta = None;
                    s.meta_fail += 1;
                    s.meta_pending = false;
                });
            }
            self.state.dirty = true;
            if let Some(pl) = self.state.playing.clone() {
                if pl.path == path && self.state.lrc.is_none() {
                    self.load_lyrics_for(&pl);
                }
            }
        }
    }

    // ---------------- 歌词 ----------------
    pub fn rebuild_lyrics_index(&mut self) {
        self.state.lyrics_index = self.lyrics_cache.build_index(&self.lrc_dirs, false);
        self.state.lyrics_ready = true;
        self.state.dirty = true;
    }

    pub fn load_lyrics_for(&mut self, song: &Song) {
        if let Some(url) = &song.lyric_url {
            if let Some(cached) = self.remote_lyrics.get(&song.path) {
                self.state.lrc = cached.clone().map(|mut l| {
                    l.file = None;
                    l.score = 100;
                    l
                });
                self.state.dirty = true;
                return;
            }
            self.state.lrc = None;
            self.state.dirty = true;
            let (tx, rx) = mpsc::channel();
            let url = url.clone();
            thread::spawn(move || {
                let r = remote::fetch_text(&url);
                let _ = tx.send(r);
            });
            self.pending_lyrics
                .push((song.path.clone(), song.name.clone(), rx));
            return;
        }
        let hit = lyrics::match_song(song, &self.state.lyrics_index);
        self.state.lrc = hit.map(|h| Lrc {
            lines: h.item.parsed.lines.clone(),
            meta: h.item.parsed.meta.clone(),
            file: Some(h.item.file.clone()),
            score: h.score,
        });
        self.state.dirty = true;
    }

    pub(super) fn on_lyrics_fetched(
        &mut self,
        path: &str,
        name: &str,
        res: Result<Option<String>, String>,
    ) {
        match res {
            Ok(text_opt) => {
                let parsed: Option<Lrc> = match text_opt {
                    None => None,
                    Some(text) => {
                        let p = lyrics::parse_lrc(&text, name);
                        if p.lines.is_empty() {
                            None
                        } else {
                            Some(Lrc {
                                lines: p.lines,
                                meta: p.meta,
                                file: None,
                                score: 100,
                            })
                        }
                    }
                };
                self.remote_lyrics.insert(path.to_string(), parsed.clone());
                if let Some(pl) = &self.state.playing {
                    if pl.path == path {
                        self.state.lrc = parsed;
                        self.state.dirty = true;
                    }
                }
            }
            Err(e) => {
                let is_cur = self
                    .state
                    .playing
                    .as_ref()
                    .map(|p| p.path == path)
                    .unwrap_or(false);
                if is_cur {
                    self.say(&format!("歌词加载失败：{}", e), 3000);
                }
            }
        }
    }
}
