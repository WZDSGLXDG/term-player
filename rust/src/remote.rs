//! 远程库客户端：把 share-music 的 /api/list 递归抓成本地扫描同形的 song 列表。
//! 逐条对齐 Node lib/remote.js：每个请求 15 秒超时，BFS 逐目录抓取，深度 12、数量上限 20000。

use crate::library::{compare_zh, Song};
use serde_json::Value;
use std::collections::VecDeque;
use std::time::Duration;

pub const REMOTE_PREFIX: &str = "remote:/";

fn base_of(base: &str) -> String {
    base.trim_end_matches('/').to_string()
}

fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        let c = *b;
        if c.is_ascii_alphanumeric()
            || matches!(
                c,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{:02X}", c));
        }
    }
    out
}

fn is_timeout(e: &ureq::Error) -> bool {
    matches!(e, ureq::Error::Timeout(_))
}

#[cfg(not(windows))]
#[allow(deprecated)] // rustls 0.23.48+ 标 deprecate ring provider（无后量子算法）；aws-lc 需要 C 工具链，这里坚持 ring
fn rustls_provider() -> std::sync::Arc<rustls::crypto::CryptoProvider> {
    std::sync::Arc::new(rustls::crypto::ring::default_provider())
}

pub fn agent_config() -> ureq::config::Config {
    // ureq 3 的默认 provider 是 Rustls；必须显式选 provider，否则 https 请求会直接 panic。
    // Windows 用系统 schannel（native-tls）；非 Windows 用 rustls + ring（纯 Rust 加密后端，
    // 不依赖系统 OpenSSL 头文件，Termux/Linux 只需 C 编译器编 ring）。
    #[cfg(windows)]
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    #[cfg(not(windows))]
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(rustls_provider())
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
}

fn http_get(url: &str, accept: &str) -> Result<(u16, String), String> {
    let agent = ureq::Agent::new_with_config(agent_config());
    match agent.get(url).header("accept", accept).call() {
        Ok(mut res) => {
            let status = res.status().as_u16();
            let text = res
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("读取响应失败: {}", e))?;
            Ok((status, text))
        }
        Err(e) => {
            if is_timeout(&e) {
                Err("__TIMEOUT__".to_string())
            } else {
                Err(e.to_string())
            }
        }
    }
}

fn get_json(base: &str, token: &str, rel: &str) -> Result<Value, String> {
    let mut url = format!(
        "{}/api/list?t={}",
        base_of(base),
        encode_uri_component(token)
    );
    if !rel.is_empty() {
        url.push_str("&path=");
        url.push_str(&encode_uri_component(rel));
    }
    match http_get(&url, "application/json") {
        Ok((status, text)) => {
            if !(200..300).contains(&status) {
                let cut: String = text.chars().take(80).collect();
                let suffix = if cut.is_empty() {
                    String::new()
                } else {
                    format!("：{}", cut)
                };
                return Err(format!("远程库返回 {}{}", status, suffix));
            }
            serde_json::from_str::<Value>(&text)
                .map_err(|e| format!("远程库返回的不是 JSON: {}", e))
        }
        Err(e) if e == "__TIMEOUT__" => Err("远程库超时（15 秒没响应）".to_string()),
        Err(e) => Err(e),
    }
}

#[derive(Clone, Debug, Default)]
pub struct RemoteFile {
    pub path: String,
    pub name: String,
    pub size: u64,
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn to_song(
    base: &str,
    token: &str,
    mp3: bool,
    rel_dir_posix: &str,
    f: &RemoteFile,
    bitrate: u64,
) -> Song {
    let rel = &f.path;
    let name = &f.name;
    let dot = name.rfind('.');
    let (ext, base_name) = match dot {
        Some(i) if i > 0 => (name[i..].to_lowercase(), name[..i].to_string()),
        _ => (String::new(), name.clone()),
    };
    let br = if bitrate > 0 {
        format!("&br={}", bitrate)
    } else {
        String::new()
    };
    let b = base_of(base);
    let url = format!(
        "{}/media?path={}{}{}&t={}",
        b,
        encode_uri_component(rel),
        if mp3 { "&mp3=1" } else { "" },
        br,
        encode_uri_component(token)
    );
    let lyric_url = format!(
        "{}/api/lyrics?path={}&t={}",
        b,
        encode_uri_component(rel),
        encode_uri_component(token)
    );
    let sep = std::path::MAIN_SEPARATOR;
    let rel_dir = if rel_dir_posix.is_empty() {
        String::new()
    } else {
        rel_dir_posix.replace('/', &sep.to_string())
    };
    Song {
        path: format!("{}{}", REMOTE_PREFIX, rel),
        base: base_name,
        name: name.clone(),
        ext,
        rel_dir,
        rel_path: rel.clone(),
        size: f.size,
        mtime: 0.0,
        url: Some(url),
        lyric_url: Some(lyric_url),
        ..Default::default()
    }
}

/// 取歌词原文：404 表示这首没有（返回 None），其余错误抛出去。
pub fn fetch_text(url: &str) -> Result<Option<String>, String> {
    match http_get(url, "text/plain") {
        Ok((status, text)) => {
            if status == 404 {
                Ok(None)
            } else if !(200..300).contains(&status) {
                Err(format!("歌词请求返回 {}", status))
            } else {
                Ok(Some(text))
            }
        }
        Err(e) if e == "__TIMEOUT__" => Err("歌词请求超时（15 秒没响应）".to_string()),
        Err(e) => Err(e),
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScanOpts {
    pub base: String,
    pub token: String,
    pub mp3: bool,
    pub bitrate: u64,
    pub depth: usize,
}

impl ScanOpts {
    pub fn new(base: &str, token: &str, mp3: bool, bitrate: u64) -> Self {
        Self {
            base: base.to_string(),
            token: token.to_string(),
            mp3,
            bitrate,
            depth: 12,
        }
    }
}

fn parse_node(data: &Value) -> (Vec<RemoteFile>, Vec<String>) {
    let files = data
        .get("files")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|f| RemoteFile {
                    path: str_of(f, "path"),
                    name: str_of(f, "name"),
                    size: f.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    let dirs = data
        .get("dirs")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(|d| str_of(d, "path")).collect())
        .unwrap_or_default();
    (files, dirs)
}

/// 广度优先逐目录抓；单目录失败不致命（跳过继续）。
pub fn scan_list(opts: &ScanOpts) -> Result<Vec<Song>, String> {
    if opts.base.is_empty() {
        return Err("没有远程地址".to_string());
    }
    if opts.token.is_empty() {
        return Err("没有远程 token".to_string());
    }
    let depth = if opts.depth == 0 { 12 } else { opts.depth };
    let first = get_json(&opts.base, &opts.token, "")?;
    let mut queue: VecDeque<(String, Value)> = VecDeque::new();
    queue.push_back((String::new(), first));
    let mut out: Vec<Song> = Vec::new();
    while let Some((rel, data)) = queue.pop_front() {
        let (files, dirs) = parse_node(&data);
        for f in &files {
            out.push(to_song(
                &opts.base,
                &opts.token,
                opts.mp3,
                &rel,
                f,
                opts.bitrate,
            ));
        }
        if out.len() > 20000 {
            break;
        }
        let segs = if rel.is_empty() {
            0
        } else {
            rel.split('/').count()
        };
        if segs >= depth {
            continue;
        }
        for d in dirs {
            if let Ok(node) = get_json(&opts.base, &opts.token, &d) {
                queue.push_back((d, node));
            }
        }
    }
    out.sort_by(|a, b| compare_zh(&a.path, &b.path));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_song_builds_urls() {
        let f = RemoteFile {
            path: "中V/眠/a.flac".into(),
            name: "a.flac".into(),
            size: 10,
        };
        let s = to_song("https://x.test/", "tok", true, "中V/眠", &f, 192);
        assert_eq!(s.path, "remote:/中V/眠/a.flac");
        assert_eq!(s.base, "a");
        assert_eq!(s.ext, ".flac");
        assert_eq!(s.rel_dir, ["中V", "眠"].join(std::path::MAIN_SEPARATOR_STR));
        assert!(s.url.unwrap().contains("mp3=1&br=192&t=tok"));
        assert!(s.lyric_url.unwrap().contains("/api/lyrics?path="));
    }

    #[test]
    fn http_client_uses_expected_tls_provider() {
        // 回归：ureq 3 默认走 Rustls，未开对应特性时会 panic；必须按平台显式选 provider。
        let cfg = agent_config();
        #[cfg(windows)]
        assert_eq!(
            cfg.tls_config().provider(),
            ureq::tls::TlsProvider::NativeTls
        );
        #[cfg(not(windows))]
        {
            assert_eq!(cfg.tls_config().provider(), ureq::tls::TlsProvider::Rustls);
            assert!(cfg
                .tls_config()
                .unversioned_rustls_crypto_provider()
                .is_some());
        }
    }
}
