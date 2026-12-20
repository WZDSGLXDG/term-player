//! 零依赖的可执行文件定位：PATH 解析 + "存在且是文件"的判断。
//! 对齐 Node lib/toolsearch.js：候选顺序由调用方决定，这里只提供公共底座。

use std::path::Path;

pub fn is_file(p: &str) -> bool {
    !p.is_empty() && Path::new(p).is_file()
}

/// PATH 里的目录：跳过空项、trim，并去掉包在整项外层的双引号。
pub fn path_dirs() -> Vec<String> {
    let path = std::env::var("PATH").unwrap_or_default();
    let sep = if cfg!(windows) { ';' } else { ':' };
    path.split(sep)
        .map(|d| {
            let t = d.trim();
            if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
                t[1..t.len() - 1].to_string()
            } else {
                t.to_string()
            }
        })
        .filter(|d| !d.is_empty())
        .collect()
}

/// 按给定顺序返回第一个存在的文件，都没有返回 None。
pub fn first_file(cands: &[String]) -> Option<String> {
    cands.iter().find(|c| is_file(c)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_file_picks_existing() {
        let exe = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let cands = vec!["Z:\\nope\\nope.exe".to_string(), exe.clone()];
        assert_eq!(first_file(&cands), Some(exe));
        assert_eq!(first_file(&["Z:\\nope".to_string()]), None);
    }
}
