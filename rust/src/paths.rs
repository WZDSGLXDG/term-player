//! 路径规范化：缓存键、续播匹配都用同一个写法。
//! Windows 文件名大小写不敏感，D:\Glx\Music 和 D:\glx\Music 是同一个文件。

use std::path::{Component, Path, PathBuf};

pub const CASE_INSENSITIVE: bool = cfg!(windows);

/// 词法规范化：去掉 `.`，折叠 `..`（不访问文件系统）。
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 等价于 Node 的 path.resolve：相对路径相对当前目录，再词法规范化。
pub fn resolve(p: &str) -> PathBuf {
    let pb = PathBuf::from(p);
    let abs = if pb.is_absolute() {
        pb
    } else {
        let mut base = std::env::current_dir().unwrap_or_default();
        base.push(pb);
        base
    };
    normalize(&abs)
}

/// 缓存键 / 续播匹配键。
pub fn path_key(p: &str) -> String {
    let s = resolve(p).to_string_lossy().into_owned();
    if CASE_INSENSITIVE {
        s.to_lowercase()
    } else {
        s
    }
}

/// `path_key` 的文件系统版（入参已是 Path）。Windows 上直接小写，不访问磁盘。
pub fn path_key_of(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if CASE_INSENSITIVE {
        s.to_lowercase()
    } else {
        s
    }
}

/// 等价于 path.relative(from, to)：两边都先解析，to 在 from 之下就返回相对部分。
pub fn relative(from: &str, to: &str) -> String {
    let a = resolve(from);
    let b = resolve(to);
    let a_comps: Vec<_> = a.components().collect();
    let b_comps: Vec<_> = b.components().collect();
    let mut i = 0;
    while i < a_comps.len() && i < b_comps.len() {
        let eq = if CASE_INSENSITIVE {
            a_comps[i].as_os_str().to_string_lossy().to_lowercase()
                == b_comps[i].as_os_str().to_string_lossy().to_lowercase()
        } else {
            a_comps[i] == b_comps[i]
        };
        if !eq {
            break;
        }
        i += 1;
    }
    let mut out = PathBuf::new();
    for _ in i..a_comps.len() {
        out.push("..");
    }
    for c in &b_comps[i..] {
        out.push(c.as_os_str());
    }
    out.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_is_lexical_and_absolute() {
        let r = resolve("a/./b/../c");
        assert!(r.is_absolute());
        assert!(r.ends_with(Path::new("a").join("c")));
    }

    #[test]
    fn key_normalizes_case_on_windows() {
        let a = path_key(r"D:\Glx\Music");
        let b = path_key(r"D:\glx\Music");
        if cfg!(windows) {
            assert_eq!(a, b);
            assert!(a.ends_with(r"\glx\music"));
        }
    }

    #[test]
    fn relative_descendant() {
        let root = std::env::temp_dir().join("tp-rel-root");
        let target = root.join("中V").join("眠").join("a.flac");
        let rel = relative(&root.to_string_lossy(), &target.to_string_lossy());
        assert_eq!(
            rel,
            ["中V", "眠", "a.flac"].join(std::path::MAIN_SEPARATOR_STR)
        );
    }
}
