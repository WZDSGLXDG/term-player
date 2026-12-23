# 贡献者

## WZDSGLXDG — 作者 / 维护者

- 需求定义与功能取舍：歌词视图、列表视图、搜索、三种播放模式、启动即暂停、10 段均衡器与远程库
- 交互设计与验收标准，亲自试用并反馈每一版问题（包括真机上的远程慢载入、关闭终端后 mpv 孤儿）
- 全部代码的审阅与发布决策
- 项目所有权与维护责任

## 墨（Mo）— AI 编程助手（实现者）

- **Rust 重写**：从零实现 `rust/`（`app` / `backend` / `render` / `config` / `library` / `lyrics` / `probe` / `remote` / `eq` 等 16 个模块，lib + bin 同名 `tp`）；逐帧对齐旧渲染（27 帧 golden 快照），在 Windows、WSL、Android 模拟器与真机 Termux 上完成交叉构建 / 原生构建与实跑验证
- **缺陷排查与修复**：Windows 命名管道 IPC 互锁、关闭终端后 mpv 孤儿（Job Object）、远程载入超时重试与 share-music 流槽泄漏、元数据队列停泵、一次性配置写入失败退出码、配置损坏保护、路径大小写与窄屏渲染等
- **测试**：Rust 101 项（Windows；WSL 100 项）+ 终端边界 ConPTY 自动化 + 渲染尺寸矩阵 + 真实曲库自检 + 真机 / 模拟器实测；golden 27 帧逐行对齐
- **文档与发布**：根 README（2026-12-23 重写为 Rust 单版本，含三张实际运行截图）、`rust/README.md`、`rust/PLAN.md`、`rust/tests/PARITY.md`、交接文档、打包脚本与发布包；2026-12-23 清理 Node 版
- **历史（Node 版，已清理）**：`player.js` 拆分与 `lib/` 模块化、16 处缺陷修复、Node 单元测试扩到 438 项（代码保留在 git 历史与 `main` 分支）

> 「墨」的 GitHub 账号是 [@MO-0711](https://github.com/MO-0711)，
> 提交使用 `353363618+MO-0711@users.noreply.github.com`。
> 在此之前的 5 个历史提交由 WZDSGLXDG 以作者身份代提交（当时「墨」还没有账号），
> 历史保持原样未改动。
>
> 版权与维护责任归 WZDSGLXDG：AI 无法承担法律责任，这一点不因署名而改变。
