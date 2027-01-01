//! 歌单作用域（外部维护、只读的 `.m3u8`）：从 `<配置目录>/playlists/` 重读歌单、解析条目的本地/远程歌曲、
//! 进入/退出/恢复上次所在的歌单。[`[` `]` 循环在 catalog.rs，文件解析/解析到歌曲在 `crate::playlists`。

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
}
