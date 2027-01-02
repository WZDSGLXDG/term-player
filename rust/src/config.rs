//! 配置读写 + "记住听到哪"：只碰 config.json，不碰界面。
//! 对齐 Node lib/config.js：原子写（tmp+rename）、损坏保护、pathKey 大小写无关续播、10 秒节流。

use crate::eq::{self, EqState};
use crate::library::Song;
use crate::paths::path_key;
use serde_json::{Map, Value};
use std::path::PathBuf;

/// 配置目录：优先环境变量 `TP_CONFIG_DIR`；否则从可执行文件所在目录向上找仓库根
/// （含 `rust/Cargo.toml` 的目录；开发时目标是 `rust/target/<profile>/tp.exe`，
/// 配置仍放在仓库根与旧版共用）；找不到就用可执行文件所在目录
/// （便携包：tp.exe 与 config.json 放一起；Termux 上就是 tp 所在目录）。
pub fn default_config_dir() -> PathBuf {
    if let Ok(d) = std::env::var("TP_CONFIG_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let start = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    find_repo_root(&start).unwrap_or(start)
}

/// 从 `start` 向上找仓库根：含 `rust/Cargo.toml` 的目录（2026-12-23 清理 Node 版后，
/// 不再用 `player.js` + `lib/` 当标记）。
fn find_repo_root(start: &std::path::Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    for _ in 0..7 {
        if dir.join("rust").join("Cargo.toml").is_file() {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

pub fn default_config_path() -> PathBuf {
    default_config_dir().join("config.json")
}

/// JSON 数字：整数就用整数形式（Node JSON.stringify 不输出 `1.0`）。
pub fn num(v: f64) -> Value {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 9e15 {
        Value::from(v as i64)
    } else if v.is_finite() {
        Value::from(v)
    } else {
        Value::Null
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct ConfigStore {
    pub path: PathBuf,
    pub persist: bool,
    /// 读配置失败（JSON 损坏/被占用/无权限）时置 true：这种情况下绝不能拿空配置
    /// 去 merge 后覆盖原文件，否则用户的曲库路径、音量、续播点会一次性清空。
    pub broken: bool,
    last_state_save_ms: u64,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            persist: true,
            broken: false,
            last_state_save_ms: 0,
        }
    }

    pub fn with_default_path() -> Self {
        Self::new(default_config_path())
    }

    pub fn set_persist(&mut self, v: bool) {
        self.persist = v;
    }

    /// 等价 Node loadConfig：返回普通对象（否则空对象）。读坏时置 broken 并打印一次。
    pub fn load(&mut self) -> Map<String, Value> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(map)) => {
                    self.broken = false;
                    map
                }
                Ok(_) => {
                    // 数组/字符串/数字/null 一律当空配置（但不算"读坏"，与 Node 一致）
                    self.broken = false;
                    Map::new()
                }
                Err(e) => {
                    self.broken = true;
                    crate::ui::stderr_warn(&format!(
                        "读配置失败（这次不写盘，免得覆盖原文件）: {}",
                        e
                    ));
                    Map::new()
                }
            },
            Err(e) => {
                if e.kind() == std::io::ErrorKind::NotFound {
                    self.broken = false;
                } else {
                    self.broken = true;
                    crate::ui::stderr_warn(&format!(
                        "读配置失败（这次不写盘，免得覆盖原文件）: {}",
                        e
                    ));
                }
                Map::new()
            }
        }
    }

    pub fn load_value(&mut self) -> Value {
        Value::Object(self.load())
    }

    /// 等价 Node saveConfig：读当前 → 合并 patch → 原子写。
    pub fn save(&mut self, patch: &Map<String, Value>) -> bool {
        if !self.persist {
            return false;
        }
        let cur = self.load();
        if self.broken {
            return false;
        }
        let mut next = cur;
        for (k, v) in patch {
            next.insert(k.clone(), v.clone());
        }
        let mut text = match serde_json::to_string_pretty(&Value::Object(next)) {
            Ok(t) => t,
            Err(e) => {
                crate::ui::stderr_warn(&format!("写配置失败: {}", e));
                return false;
            }
        };
        text.push('\n');
        let tmp = PathBuf::from(format!(
            "{}.{}.tmp",
            self.path.to_string_lossy(),
            std::process::id()
        ));
        let ok = (|| -> std::io::Result<()> {
            std::fs::write(&tmp, text.as_bytes())?;
            std::fs::rename(&tmp, &self.path)?;
            Ok(())
        })();
        match ok {
            Ok(()) => true,
            Err(e) => {
                crate::ui::stderr_warn(&format!("写配置失败: {}", e));
                let _ = std::fs::remove_file(&tmp);
                false
            }
        }
    }

    /// 10 秒节流写盘；只有写成功才推进窗口。`force=true` 时立即写。
    pub fn save_play_state(&mut self, patch: &Map<String, Value>, force: bool) -> bool {
        let now = now_ms();
        if !force && now.saturating_sub(self.last_state_save_ms) < 10_000 {
            return false;
        }
        let ok = self.save(patch);
        if ok {
            self.last_state_save_ms = now;
        }
        ok
    }
}

/// 启动时该从第几首、哪个位置开始（命令行 --start 优先，其次上次进度）。
/// `cli_start` 的 None 表示"没给"——`Some(0.0)` 是合法值（明确要求从头放）。
#[derive(Clone, Debug, PartialEq)]
pub struct ResumeTarget {
    pub index: usize,
    pub pos: f64,
    pub found: bool,
}

pub fn resume_target(view: &[Song], last: Option<&Value>, cli_start: Option<f64>) -> ResumeTarget {
    let start_pos = cli_start.unwrap_or(0.0);
    let fallback = ResumeTarget {
        index: 0,
        pos: start_pos,
        found: false,
    };
    let Some(last) = last.and_then(|l| l.as_object()) else {
        return fallback;
    };
    let Some(last_path) = last.get("path").and_then(|p| p.as_str()) else {
        return fallback;
    };
    if last_path.is_empty() {
        return fallback;
    }
    let key = path_key(last_path);
    let Some(i) = view.iter().position(|s| path_key(&s.path) == key) else {
        return fallback;
    };
    let last_pos = last.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let pos = match cli_start {
        Some(v) => v,
        None => {
            if last_pos > 3.0 {
                last_pos
            } else {
                0.0
            }
        }
    };
    ResumeTarget {
        index: i,
        pos,
        found: true,
    }
}

/// 后端状态快照：playStateRecord 只需要这几个数。
pub struct BackendSnapshot {
    pub volume: f64,
    pub speed: f64,
    pub file: Option<String>,
    pub duration: f64,
    pub position: f64,
}

/// 这次该往配置里写什么（纯函数，不碰磁盘）。对齐 Node playStateRecord。
pub fn play_state_record(
    eq_state: &EqState,
    view_mode: &str,
    playlist_scope: Option<&str>,
    dir_filter: Option<&str>,
    playing: Option<&Song>,
    backend: Option<&BackendSnapshot>,
) -> Map<String, Value> {
    let mut patch = Map::new();
    if let Some(b) = backend {
        patch.insert("volume".into(), num(b.volume));
        patch.insert(
            "speed".into(),
            num(if b.speed != 0.0 { b.speed } else { 1.0 }),
        );
    }
    patch.insert("eqOn".into(), Value::Bool(eq_state.on));
    patch.insert(
        "eqGains".into(),
        Value::Array(eq_state.gains.iter().map(|g| Value::from(*g)).collect()),
    );
    patch.insert("eqPreamp".into(), Value::from(eq_state.preamp));
    patch.insert("eqBass".into(), Value::from(eq_state.bass));
    patch.insert("eqTreble".into(), Value::from(eq_state.treble));
    patch.insert("eqLimit".into(), Value::Bool(eq_state.limit));
    patch.insert("viewMode".into(), Value::String(view_mode.to_string()));
    patch.insert(
        "playlist".into(),
        match playlist_scope {
            Some(n) if !n.is_empty() => Value::String(n.to_string()),
            _ => Value::Null,
        },
    );
    patch.insert(
        "dirFilter".into(),
        match dir_filter {
            Some(f) if !f.is_empty() => Value::String(f.to_string()),
            _ => Value::Null,
        },
    );
    if let Some(s) = playing {
        if !s.path.is_empty() {
            let loaded = backend
                .and_then(|b| b.file.as_deref())
                .map(|f| f == s.path)
                .unwrap_or(false);
            if loaded {
                let b = backend.unwrap();
                let meta_dur = s.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
                let dur = if b.duration != 0.0 {
                    b.duration
                } else {
                    meta_dur
                };
                let mut pos = b.position;
                if pos <= 3.0 || (dur > 0.0 && pos >= dur - 5.0) {
                    pos = 0.0;
                }
                let mut last = Map::new();
                last.insert("path".into(), Value::String(s.path.clone()));
                last.insert("position".into(), num((pos + 0.5).floor()));
                last.insert("at".into(), Value::from(now_ms()));
                patch.insert("last".into(), Value::Object(last));
            }
        }
    }
    patch
}

/// 从 JSON 配置对象里取 eq 相关值。
pub fn eq_from_config(cfg: &Map<String, Value>) -> EqState {
    let on = cfg.get("eqOn").and_then(|v| v.as_bool()).unwrap_or(false);
    let gains = cfg
        .get("eqGains")
        .map(eq::gains_from_value)
        .unwrap_or(eq::DEFAULT_GAINS);
    let mut st = EqState {
        on,
        gains,
        ..EqState::default()
    };
    if let Some(v) = cfg.get("eqPreamp").and_then(|v| v.as_f64()) {
        st.preamp = eq::clamp_gain(v);
    }
    if let Some(v) = cfg.get("eqBass").and_then(|v| v.as_f64()) {
        st.bass = eq::clamp_gain(v);
    }
    if let Some(v) = cfg.get("eqTreble").and_then(|v| v.as_f64()) {
        st.treble = eq::clamp_gain(v);
    }
    st.limit = cfg
        .get("eqLimit")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    st
}

/// 把 config 里的 `eqGains` 等序列化为 patch 用的值。
pub fn eq_patch(eq_state: &EqState) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("eqOn".into(), Value::Bool(eq_state.on));
    m.insert(
        "eqGains".into(),
        Value::Array(eq_state.gains.iter().map(|g| Value::from(*g)).collect()),
    );
    m.insert("eqPreamp".into(), Value::from(eq_state.preamp));
    m.insert("eqBass".into(), Value::from(eq_state.bass));
    m.insert("eqTreble".into(), Value::from(eq_state.treble));
    m.insert("eqLimit".into(), Value::Bool(eq_state.limit));
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Meta;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "tp-rs-test-{}-{}-{}",
            tag,
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn song(path: &str) -> Song {
        Song {
            path: path.into(),
            base: "a".into(),
            name: "a.flac".into(),
            ext: ".flac".into(),
            rel_dir: String::new(),
            rel_path: "a.flac".into(),
            size: 0,
            mtime: 0.0,
            ..Default::default()
        }
    }

    #[test]
    fn roundtrip_preserves_all_fields() {
        let d = tmpdir("rt");
        let p = d.join("config.json");
        let mut st = ConfigStore::new(p.clone());
        let mut patch = Map::new();
        patch.insert("musicDir".into(), Value::String(r"D:\Glx\Music".into()));
        patch.insert("volume".into(), Value::from(120));
        patch.insert("unknownField".into(), Value::Bool(true));
        assert!(st.save(&patch));
        let mut st2 = ConfigStore::new(p.clone());
        let loaded = st2.load();
        assert_eq!(loaded.get("musicDir").unwrap(), r"D:\Glx\Music");
        assert_eq!(loaded.get("unknownField").unwrap(), &Value::Bool(true));
        // 合并写不回丢字段
        let mut patch2 = Map::new();
        patch2.insert("volume".into(), Value::from(80));
        assert!(st2.save(&patch2));
        let loaded2 = st2.load();
        assert_eq!(loaded2.get("musicDir").unwrap(), r"D:\Glx\Music");
        assert_eq!(loaded2.get("volume").unwrap(), &Value::from(80));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn broken_json_is_not_overwritten() {
        let d = tmpdir("broken");
        let p = d.join("config.json");
        std::fs::write(&p, "{ not json").unwrap();
        let mut st = ConfigStore::new(p.clone());
        let m = st.load();
        assert!(m.is_empty());
        assert!(st.broken);
        let mut patch = Map::new();
        patch.insert("volume".into(), Value::from(50));
        assert!(!st.save(&patch));
        // 原内容还在
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn array_json_is_empty_config_not_broken() {
        let d = tmpdir("arr");
        let p = d.join("config.json");
        std::fs::write(&p, "[1,2]").unwrap();
        let mut st = ConfigStore::new(p.clone());
        assert!(st.load().is_empty());
        assert!(!st.broken);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn persist_false_never_writes() {
        let d = tmpdir("nopersist");
        let p = d.join("config.json");
        let mut st = ConfigStore::new(p.clone());
        st.set_persist(false);
        let mut patch = Map::new();
        patch.insert("volume".into(), Value::from(50));
        assert!(!st.save(&patch));
        assert!(!p.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn resume_rules() {
        let view = vec![song(r"D:\Music\A.flac"), song(r"D:\Music\B.flac")];
        // 没给 start：用上次位置（>3 才用）
        let last = serde_json::json!({"path": r"D:\Music\B.flac", "position": 42});
        let rt = resume_target(&view, Some(&last), None);
        assert!(rt.found);
        assert_eq!(rt.index, 1);
        assert_eq!(rt.pos, 42.0);
        // 上次位置 <=3 当作 0
        let last2 = serde_json::json!({"path": r"D:\Music\B.flac", "position": 2});
        assert_eq!(resume_target(&view, Some(&last2), None).pos, 0.0);
        // --start 0 优先于上次进度
        let rt0 = resume_target(&view, Some(&last), Some(0.0));
        assert_eq!(rt0.pos, 0.0);
        assert_eq!(rt0.index, 1);
        // 找不到歌 → 第 0 首，未 found
        let last3 = serde_json::json!({"path": r"D:\Music\Z.flac", "position": 9});
        let rt3 = resume_target(&view, Some(&last3), None);
        assert!(!rt3.found);
        assert_eq!(rt3.index, 0);
        // 没有 last
        let rt4 = resume_target(&view, None, Some(12.0));
        assert!(!rt4.found);
        assert_eq!(rt4.pos, 12.0);
    }

    #[test]
    fn play_state_record_rules() {
        let mut s = song(r"D:\Music\A.flac");
        s.meta = Some(Meta {
            ok: true,
            duration: 200.0,
            ..Default::default()
        });
        let eq_state = EqState::default();
        // 后端还没载入这首：不写 last
        let be = BackendSnapshot {
            volume: 100.0,
            speed: 1.0,
            file: Some("other".into()),
            duration: 200.0,
            position: 50.0,
        };
        let rec = play_state_record(&eq_state, "lyrics", None, None, Some(&s), Some(&be));
        assert!(!rec.contains_key("last"));
        assert_eq!(rec.get("volume").unwrap(), &Value::from(100));
        assert_eq!(rec.get("playlist").unwrap(), &Value::Null);
        // 已载入：写 last；开头 3 秒内归 0
        let be2 = BackendSnapshot {
            volume: 100.0,
            speed: 1.0,
            file: Some(s.path.clone()),
            duration: 200.0,
            position: 2.0,
        };
        let rec2 = play_state_record(&eq_state, "lyrics", None, None, Some(&s), Some(&be2));
        let last = rec2.get("last").unwrap().as_object().unwrap();
        assert_eq!(last.get("position").unwrap(), &Value::from(0));
        // 正常位置
        let be3 = BackendSnapshot {
            volume: 100.0,
            speed: 1.0,
            file: Some(s.path.clone()),
            duration: 200.0,
            position: 50.6,
        };
        let rec3 = play_state_record(
            &eq_state,
            "lyrics",
            Some("通勤"),
            Some("中V"),
            Some(&s),
            Some(&be3),
        );
        let last3 = rec3.get("last").unwrap().as_object().unwrap();
        assert_eq!(last3.get("position").unwrap(), &Value::from(51));
        assert_eq!(rec3.get("dirFilter").unwrap(), &Value::from("中V"));
        assert_eq!(rec3.get("playlist").unwrap(), &Value::from("通勤"));
        // 结尾 5 秒内归 0
        let be4 = BackendSnapshot {
            volume: 100.0,
            speed: 1.0,
            file: Some(s.path.clone()),
            duration: 200.0,
            position: 198.0,
        };
        let rec4 = play_state_record(&eq_state, "lyrics", None, None, Some(&s), Some(&be4));
        let last4 = rec4.get("last").unwrap().as_object().unwrap();
        assert_eq!(last4.get("position").unwrap(), &Value::from(0));
        assert_eq!(rec4.get("playlist").unwrap(), &Value::Null);
    }

    #[test]
    fn repo_root_marker_is_rust_cargo_toml() {
        let repo = tmpdir("repo-root");
        std::fs::create_dir_all(repo.join("rust").join("target").join("release")).unwrap();
        std::fs::write(
            repo.join("rust").join("Cargo.toml"),
            "[package]\nname='x'\n",
        )
        .unwrap();
        let deep = repo.join("rust").join("target").join("release");
        assert_eq!(find_repo_root(&deep), Some(repo.clone()));
        // 便携包 / Termux：exe 旁边没有 rust/Cargo.toml → 不认作仓库根，配置跟着 exe 走
        let portable = tmpdir("portable");
        assert_eq!(find_repo_root(&portable), None);
        // 标记只看文件是否存在，不要求 rust/target 存在（刚 clone、还没构建也可以有配置）
        let fresh = tmpdir("fresh-clone");
        std::fs::create_dir_all(fresh.join("rust")).unwrap();
        std::fs::write(fresh.join("rust").join("Cargo.toml"), "[package]\n").unwrap();
        assert_eq!(find_repo_root(&fresh), Some(fresh));
        let _ = std::fs::remove_dir_all(&repo);
    }
}
