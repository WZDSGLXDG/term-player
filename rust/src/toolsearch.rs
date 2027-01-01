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

/// 在 PATH（Windows 还先看 `C:\ffmpeg\bin`，候选带 `.exe` 与无扩展名两种）里找外部工具；
/// 都找不到时原样返回工具名（让后续启动报错指出缺什么）。
pub fn find_tool(name: &str) -> String {
    let win = cfg!(windows);
    let mut dirs: Vec<String> = Vec::new();
    if win {
        dirs.push("C:\\ffmpeg\\bin".to_string());
    }
    dirs.extend(path_dirs());
    let exts: &[&str] = if win { &[".exe", ""] } else { &[""] };
    let mut cands: Vec<String> = Vec::new();
    for d in &dirs {
        for e in exts {
            cands.push(
                Path::new(d)
                    .join(format!("{}{}", name, e))
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    first_file(&cands).unwrap_or_else(|| name.to_string())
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
