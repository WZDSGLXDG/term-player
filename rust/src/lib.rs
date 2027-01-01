//! term-player 的 Rust 重写：纯逻辑模块供单测与主程序复用。
//! 模块划分与 Node 版 lib/ 一一对应，见 rust/PLAN.md。

pub mod app;
pub mod backend;
pub mod cli;
pub mod config;
pub mod eq;
pub mod format;
pub mod library;
pub mod lyrics;
pub mod paths;
pub mod playlists;
pub mod probe;
pub mod remote;
pub mod render;
pub mod selftest;
pub mod state;
pub mod toolsearch;
pub mod ui;
