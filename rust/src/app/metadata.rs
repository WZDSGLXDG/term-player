//! 元数据与歌词：可见行 ffprobe 元数据队列（缓存命中一次补齐、冷缓存每轮最多 3 个进程）、
//! 歌词索引/按歌加载（本地 + 远程回包）。曲库/侧栏行为在 collection.rs。

use super::*;

impl App {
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
