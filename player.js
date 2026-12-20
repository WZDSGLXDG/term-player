#!/usr/bin/env node
'use strict';
/**
 * 终端音乐播放器（零 npm 依赖）
 * 播放引擎：mpv（命名管道 JSON IPC，唯一后端）；元数据：ffprobe；歌词：本地 .lrc
 *
 * 用法：
 *   node player.js "<音乐目录>"
 *   node player.js "<音乐目录>" --lyrics "<歌词目录>" --lyrics "<另一个歌词目录>"
 *   node player.js "<音乐目录>" --no-recursive --volume 60
 *   node player.js "<音乐目录>" --selftest        # 非交互自检，不开 TUI
 */

const fs = require('fs');
const path = require('path');
// （无 shell 依赖，全部走 spawn / worker）

const { scan } = require('./lib/library');
const remoteLib = require('./lib/remote');
const probe = require('./lib/probe');
const lyrics = require('./lib/lyrics');
const { MpvBackend, findMpv } = require('./lib/backend-mpv');
const U = require('./lib/ui');
const R = require('./lib/render');
const SELFTEST = require('./lib/selftest');
const CFG = require('./lib/config');
const { pathDirs, firstFile } = require('./lib/toolsearch');
const { loadConfig, saveConfig, askForDir, playStateRecord, savePlayState, resumeTarget } = CFG;
const { displayName, songLabel, songArtist } = require('./lib/format');
const EQ = require('./lib/eq');

// ---------------- 参数 ----------------
function parseArgs(argv) {
  const o = {
    dir: null, lyricsDirs: [], recursive: true, volume: 80, start: 0, lyricsLines: 0,
    volumeMax: 200, eqOn: false, eqGains: EQ.DEFAULT_GAINS.slice(),
    eqPreamp: 0, eqBass: 0, eqTreble: 0, eqLimit: false,
    selftest: false, rendertest: false, playMode: null,
    volumeSet: false, startSet: false, eqOnSet: false, eqGainsSet: false, volumeMaxSet: false,
    eqPreampSet: false, eqBassSet: false, eqTrebleSet: false, eqLimitSet: false,
  };
  const rest = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--lyrics' || a === '-l') {
      const v = argv[++i];
      if (v) o.lyricsDirs.push(v);          // 缺值就忽略，别把 undefined 带进 path.resolve
    }
    else if (a === '--no-recursive') o.recursive = false;
    else if (a === '--volume' || a === '-v') {
      const n = parseInt(argv[++i], 10);
      // 这里只钳绝对上限（600），具体上限要等 mergeConfigIntoOpts 知道 volumeMax 后再钳
      if (Number.isFinite(n)) { o.volume = Math.max(0, Math.min(600, n)); o.volumeSet = true; }
    }
    else if (a === '--volume-max') {
      const n = parseInt(argv[++i], 10);
      if (Number.isFinite(n)) { o.volumeMax = Math.max(100, Math.min(600, n)); o.volumeMaxSet = true; }
    }
    else if (a === '--eq') {
      const v = String(argv[++i] || '').toLowerCase();
      if (v === 'on' || v === 'off') { o.eqOn = v === 'on'; o.eqOnSet = true; }
    }
    else if (a === '--eq-gains') {
      const v = String(argv[++i] || '').split(',').map((x) => Number(x));
      if (v.some((n) => Number.isFinite(n))) { o.eqGains = EQ.normalizeGains(v); o.eqGainsSet = true; }
    }
    else if (a === '--eq-preamp' || a === '--eq-bass' || a === '--eq-treble') {
      const key = a === '--eq-preamp' ? 'eqPreamp' : a === '--eq-bass' ? 'eqBass' : 'eqTreble';
      const n = parseInt(argv[++i], 10);
      if (Number.isFinite(n)) { o[key] = EQ.clampGain(n); o[key + 'Set'] = true; }
    }
    else if (a === '--eq-limit') { o.eqLimit = true; o.eqLimitSet = true; }
    else if (a === '--no-eq-limit') { o.eqLimit = false; o.eqLimitSet = true; }
    else if (a === '--start' || a === '-s') {
      const n = parseFloat(argv[++i]);
      if (Number.isFinite(n) && n >= 0) { o.start = n; o.startSet = true; }
    }
    else if (a === '--selftest') o.selftest = true;
    else if (a === '--rendertest') o.rendertest = true;
    else if (a === '--lyrics-lines') o.lyricsLines = parseInt(argv[++i], 10) || 0;
    else if (a === '--backend') {
      const v = String(argv[++i] || '').toLowerCase();
      if (v !== 'mpv') { console.error('只支持 mpv 后端（ffplay 已移除）'); process.exit(1); }
    }
    else if (a === '--mpv') { const v = argv[++i]; if (v) o.mpv = v; }
    else if (a === '--ao') { const v = argv[++i]; if (v) o.ao = v; }
    else if (a === '--mode' || a === '-m') o.playMode = String(argv[++i] || '').toLowerCase();
    else if (a === '--set-dir') { const v = argv[++i]; if (v) o.setDir = v; }
    else if (a === '--set-remote') { const v = argv[++i]; if (v) o.setRemote = v; }
    else if (a === '--remote') { const v = argv[++i]; if (v) o.remote = v; }
    else if (a === '--remote-token') { const v = argv[++i]; if (v) o.remoteToken = v; }
    else if (a === '--remote-bitrate') { const v = Number(argv[++i]); if (v > 0) o.remoteBitrate = v; }
    else if (a === '--no-remote-mp3') o.remoteMp3 = false;
    else if (a === '--show-config') o.showConfig = true;
    else if (a === '--forget') o.forget = true;
    else if (a === '--help' || a === '-h') o.help = true;
    else rest.push(a);
  }
  o.dir = rest[0] || null;
  return o;
}

// ---------------- 外部工具定位 ----------------
function findTool(name) {
  const win = process.platform === 'win32';
  const dirs = win ? ['C:\\ffmpeg\\bin', ...pathDirs()] : pathDirs();
  const exts = win ? ['.exe', ''] : [''];
  const cands = [];
  for (const d of dirs) for (const e of exts) cands.push(path.join(d, name + e));
  return firstFile(cands) || name;   // 找不到就交给系统解析
}

// ---------------- 状态 ----------------
const state = {
  songs: [],
  localSongs: [],   // 本地扫描结果（按 r 切库时换回来）
  remoteSongs: [],  // 远程库（/api/list 抓的），没配置就是空
  lib: 'local',     // local | remote
  view: [],
  sel: 0,
  playing: null,
  lyricsIndex: [],
  lyricsReady: true,  // false = 首帧已画、歌词索引还在后台建（歌词列先显示“歌词加载中…”）
  lrc: null,          // 当前歌词 {lines, meta, file, score}
  filter: '',
  dirFilter: null,    // null=全部；否则只看这个分类文件夹
  dirs: [],           // [{ name, count }]，按曲库顺序
  inputMode: false,
  eqPanel: null,      // { sel } = 均衡器面板打开；null = 关闭
  eqOn: false,        // 均衡器总开关
  eqGains: EQ.DEFAULT_GAINS.slice(),   // 10 段增益（dB），用户在面板里调
  eqPreamp: 0,        // 前置增益（dB）
  eqBass: 0,          // 低音架（dB）
  eqTreble: 0,        // 高音架（dB）
  eqLimit: false,     // 限幅器
  viewMode: 'lyrics', // lyrics | list
  backendName: '',
  speed: 1,
  playMode: 'all',   // all 列表循环 | one 单曲循环 | shuffle 随机（旧的 "seq" 会被忽略，自动回落到 all）
  shuffleDeck: [],   // 随机模式的待播下标队列
  resume: null,      // { path, position }：启动时要接着播的位置
  message: '',
  messageAt: 0,
  scanning: false,
  loading: false,     // playSong 正在等元数据/后端载入；这段窗口里 backend.file 还是上一首
  dirty: true,
};

let backend = null;
let opts = null;
let lrcDirs = [];
let timer = null;
let watcher = null;
let lrcWatcher = null;
let metaQueue = [];

// 配置模块需要 state 与「当前 backend」的取值器：backend 可能被整体替换（后端重启），
// 所以传的是函数而不是快照。放在这里是为了「backend 一存在就交出去」，别挪到函数定义之间。
CFG.bindRuntime(state, () => backend);

// ---------------- 工具 ----------------
function say(msg, ms = 2500) {
  state.message = msg;
  state.messageAt = Date.now() + ms;
  state.dirty = true;
}

// ---------------- 均衡器（e 面板） ----------------
// 改动立刻交给后端：mpv 用 set_property af，实时生效。
// 只在关闭面板/退出时落盘，避免每按一下左右键都写一次 config.json。
// 面板里的一行：前置增益 / 10 段 / 低音 / 高音 / 限幅器
const EQ_ITEMS = EQ.ITEMS;   // 控件表在 lib/eq.js 里只有一份

function eqState() {
  return {
    on: state.eqOn,
    gains: state.eqGains,
    preamp: state.eqPreamp,
    bass: state.eqBass,
    treble: state.eqTreble,
    limit: state.eqLimit,
  };
}

function applyEq() {
  if (backend) backend.setEq(eqState());
  state.dirty = true;
}

function closeEqPanel() {
  state.eqPanel = null;
  state.dirty = true;
  saveConfig({ eqOn: state.eqOn, eqGains: state.eqGains.slice(), eqPreamp: state.eqPreamp, eqBass: state.eqBass, eqTreble: state.eqTreble, eqLimit: state.eqLimit });
  say(state.eqOn ? '均衡器已开启' : '均衡器已关闭', 1200);
}

function adjustEqItem(delta) {
  const it = EQ_ITEMS[state.eqPanel.sel];
  if (!it) return;
  if (it.k === 'limit') {
    state.eqLimit = !state.eqLimit;
    applyEq();
    say('限幅器：' + (state.eqLimit ? '开' : '关'), 900);
    return;
  }
  const cur = EQ.valueOf(eqState(), it);
  const g = EQ.clampGain(cur + delta);
  if (g === cur) return;
  if (it.k === 'preamp') state.eqPreamp = g;
  else if (it.k === 'band') state.eqGains[it.i] = g;
  else if (it.k === 'bass') state.eqBass = g;
  else state.eqTreble = g;
  applyEq();
  say(`${it.label} ${g > 0 ? '+' : ''}${g} dB`, 900);
}

function handleEqPanelKey(buf) {
  const n = EQ_ITEMS.length;
  switch (buf) {
    case KEY.up: state.eqPanel.sel = (state.eqPanel.sel + n - 1) % n; state.dirty = true; break;
    case KEY.down: state.eqPanel.sel = (state.eqPanel.sel + 1) % n; state.dirty = true; break;
    case KEY.left: adjustEqItem(-1); break;
    case KEY.right: adjustEqItem(1); break;
    case ' ': state.eqOn = !state.eqOn; applyEq(); break;
    case 'e': case KEY.esc: case '\r': case '\n': closeEqPanel(); break;
    default: break;
  }
}


// ---------------- 库 ----------------
function resolveLyricDirs(musicDir) {
  const out = new Set();
  // 配置里的 lyricsDirs 是用户可编辑的，非字符串（数字/null）会让 path.resolve 抛错
  for (const d of opts.lyricsDirs) { if (typeof d === 'string' && d.trim()) out.add(path.resolve(d)); }
  out.add(path.resolve(musicDir));
  const parent = path.dirname(path.resolve(musicDir));
  const cands = ['lyrics', 'Lyrics', '歌词', '歌詞', 'lrc', 'LRC'];
  for (const c of cands) {
    out.add(path.join(musicDir, c));
    out.add(path.join(parent, c));
  }
  // Windows 路径大小写不敏感，"lyrics" 与 "Lyrics" 是同一目录，必须按小写去重
  const seen = new Set();
  const uniq = [];
  for (const d of out) {
    const key = path.resolve(d).toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    uniq.push(path.resolve(d));
  }
  return uniq.filter((d) => { try { return fs.statSync(d).isDirectory(); } catch { return false; } });
}

function rescan(keepPlaying = true) {
  state.scanning = true;
  state.dirty = true;

  // 本地库：远程库的列表由启动时一次性抓好，rescan 只重扫本地目录
  const list = opts.dir ? scan(opts.dir, { recursive: opts.recursive }) : [];

  // 先看文件有没有真的变。改一个 .lrc 也会连带触发这里（歌词目录常放在曲库里面），
  // 而重建 186 个对象会丢掉已探测的元数据、重算视图、还得把光标位置找回来——全是白干。
  const prev = state.localSongs;
  // prev.length > 0：首扫（state.songs 还空着）必须完整走一遍，别被"没变"挡在门外
  const same = prev.length > 0 && prev.length === list.length && list.every((f, i) => {
    const p = prev[i];
    return p && p.path === f.path && p.size === f.size && Math.abs(p.mtime - f.mtime) < 1;
  });
  if (same) {
    state.scanning = false;
    return false;
  }

  // 记住选中行是哪首歌：重建视图后下标会变，靠下标会指到别的歌上
  const selBefore = state.view[state.sel] ? state.view[state.sel].path : null;

  const prevPlaying = keepPlaying ? state.playing : null;
  // 按 path 复用旧对象：新增/删掉几首不该让整库已探测的 meta 一起丢。
  // 同 path 但 size/mtime 变了才重建，并让 probe 的缓存也忘掉（否则同一路径换了文件会读到旧时长）
  const byPath = new Map(prev.map((s) => [s.path, s]));
  state.localSongs = list.map((f) => {
    const old = byPath.get(f.path);
    if (old && old.size === f.size && Math.abs(old.mtime - f.mtime) < 1) return old;
    if (old) probe.forget(f.path);
    return { ...f, id: f.path };
  });
  if (state.lib === 'local') {
    state.songs = state.localSongs;
    rebuildDirs();
    applyFilter();
  }

  // 选中位置跟着「那首歌」走，而不是跟着下标走。
  // 也**不能**拉回正在播放那首——用户可能正翻到很远的地方找歌，一刷新就被拽回来。
  if (selBefore) {
    const vi = state.view.findIndex((s) => s.path === selBefore);
    if (vi >= 0) state.sel = vi;
  }

  if (prevPlaying) {
    // 播放中的歌可能属于「另一个库」（比如在本地库里播着歌、切到远程库再触发 rescan），
    // 所以要两个列表都找，不能只在当前 songs 里找——否则会被误判成「已被移除」而停播。
    const alive = state.localSongs.find((s) => s.path === prevPlaying.path)
      || state.remoteSongs.find((s) => s.path === prevPlaying.path);
    if (alive) {
      state.playing = alive;
    } else {
      state.playing = null;
      state.lrc = null;
      if (backend) backend.stop();
      say('当前歌曲已被移除');
    }
  }
  state.scanning = false;
  state.dirty = true;
  kickMeta();
  return true;
}

// 重新统计分类（文件夹 -> 直属曲目数，不含子文件夹），并把 dirFilter 收敛到仍然存在的分类。
// 分类是一棵树：中V\眠 自成一类，选「中V」只看**直属**的歌——已经放进小文件夹的归小文件夹，
// 不然上下选歌时会从大文件夹突然跳进子文件夹，混成一锅。计数同样是直属数，
// 跟选中后实际看到的列表长度一致（父分类因此可能是 0 首，但只要有子文件夹就仍留在树里）。
function rebuildDirs() {
  const counts = new Map();
  for (const s of state.songs) {
    const k = s.relDir || '(根目录)';
    counts.set(k, (counts.get(k) || 0) + 1);
  }
  // 歌全挪进子文件夹后，父文件夹自己会变成 0 首——照样补进树里，否则它在导航条里直接消失
  const keys = new Set(counts.keys());
  for (const k of [...keys]) {
    const parts = k.split(path.sep);
    for (let i = 1; i < parts.length; i++) keys.add(parts.slice(0, i).join(path.sep));
  }
  const cmp = (a, b) => {
    if (a === b) return 0;
    if (a === '(根目录)') return -1;   // 根目录那份始终排最前
    if (b === '(根目录)') return 1;
    const pa = a.split(path.sep);
    const pb = b.split(path.sep);
    for (let i = 0; i < Math.min(pa.length, pb.length); i++) {
      if (pa[i] !== pb[i]) return pa[i].localeCompare(pb[i], 'zh-Hans-CN', { numeric: true });
    }
    return pa.length - pb.length;   // 父分类排在子分类前面
  };
  state.dirs = [...keys]
    .map((name) => ({ name, count: counts.get(name) || 0 }))
    .sort((a, b) => cmp(a.name, b.name));
  if (state.dirFilter && !state.dirs.some((d) => d.name === state.dirFilter)) {
    state.dirFilter = null;
  }
}

// 分类只看「直属」这首歌：大文件夹不吞子文件夹里的歌
function inDir(song, name) {
  return (song.relDir || '(根目录)') === name;
}

function applyFilter() {
  const f = state.filter.trim().toLowerCase();
  let base = state.songs;
  if (state.dirFilter) {
    base = base.filter((s) => inDir(s, state.dirFilter));
  }
  state.view = f
    ? base.filter((s) => {
      const hay = [s.base, s.name, songArtist(s), (s.meta && s.meta.album) || ''].join(' ').toLowerCase();
      return hay.includes(f);
    })
    : base.slice();
  // 列表在屏幕上按文件夹分组画（见 render.js 的 renderList），上下选曲也得走同一个顺序，
  // 否则「全部」视图里按 ↓ 会在组与组之间乱跳（扫描顺序是按整条路径排的，和分组顺序未必一致）。
  // 稳定排序：同一文件夹里的歌保持扫描顺序。
  const rank = new Map(state.dirs.map((d, i) => [d.name, i]));
  const dirRank = (s) => {
    const r = rank.get(s.relDir || '(根目录)');
    return r === undefined ? state.dirs.length : r;
  };
  state.view.sort((a, b) => dirRank(a) - dirRank(b));
  // 空视图（搜索无结果）时 length-1 = -1，会把 sel 弄成负数；两端都夹一下
  if (state.sel < 0 || state.sel >= state.view.length) state.sel = Math.max(0, state.view.length - 1);
  state.shuffleDeck = [];   // 视图变了，随机牌堆里的下标就失效了
}

// 切换分类：dirs 前面插一个"全部"
function cycleDir(step) {
  const names = [null, ...state.dirs.map((d) => d.name)];
  let i = names.indexOf(state.dirFilter);
  if (i < 0) i = 0;
  i = (i + step + names.length) % names.length;
  state.dirFilter = names[i];
  applyFilter();
  savePlayState(true);   // 强制写：savePlayState 本身有 10 秒节流，刚启动就切分类会被吞掉
  const cur = state.dirFilter || '全部';
  const n = state.view.length;
  say(`分类：${cur}（${n} 首）`, 1600);
  state.dirty = true;
}

// 本地库 / 远程库切换：两边的列表都已在内存里，切过去只是换 songs 再重建分类。
// 远程列表是启动后在后台抓的；按 r 时还没好就地等它（只等这一次，不阻塞启动）
let remoteLoading = false;

async function loadRemoteLibrary(announce = false) {
  if (!opts.remote || remoteLoading) return false;
  remoteLoading = true;
  try {
    state.remoteSongs = await remoteLib.scanList({
      base: opts.remote,
      token: opts.remoteToken,
      mp3: opts.remoteMp3 !== false,
      bitrate: opts.remoteBitrate || 0,
    });
    if (state.lib === 'remote' || (!state.localSongs.length && !state.songs.length)) {
      state.lib = 'remote';
      state.songs = state.remoteSongs;
      rebuildDirs();
      applyFilter();
      state.sel = 0;
      say(`已连上远程库（${state.remoteSongs.length} 首）`, 3000);
    }
    return true;
  } catch (e) {
    // 后台抓失败不打扰正在用本地库的人；按 r 触发的才在状态栏说
    if (announce) say('连不上远程库：' + e.message, 5000);
    else console.error('连不上远程库：' + e.message);
    return false;
  } finally {
    remoteLoading = false;
    state.dirty = true;
  }
}

function switchLib() {
  const other = state.lib === 'local' ? 'remote' : 'local';
  if (other === 'remote' && !state.remoteSongs.length) {
    if (!opts.remote) {
      say('没有配置远程库（用 tp --set-remote <地址> 设置）', 3000);
      return;
    }
    if (remoteLoading) {
      say('远程库还在连，稍等一下…', 2000);
      return;
    }
    // 第一次按 r 才真正去连：启动时不等网络
    say('正在连接远程库…', 0);
    loadRemoteLibrary(true).then((ok) => { if (ok) switchLib(); });
    return;
  }
  if (other === 'local' && !state.localSongs.length) {
    say('本地库是空的', 2000);
    return;
  }
  state.lib = other;
  state.songs = other === 'remote' ? state.remoteSongs : state.localSongs;
  state.dirFilter = null;
  state.filter = '';
  rebuildDirs();
  applyFilter();
  state.sel = 0;
  say(other === 'remote' ? `已切到远程库（${state.songs.length} 首）` : `已切回本地库（${state.songs.length} 首）`, 2500);
  state.dirty = true;
}

// 背景补齐元数据（并发 3）：只探「当前播放 + 可见窗口附近」，不一次性扫全库
// 158 首的库全量探要起 158 个 ffprobe；配合磁盘缓存，第二次启动 0 次
function kickMeta() {
  const rows = (process.stdout.rows || 24);
  const from = Math.max(0, state.sel - 6);
  const to = Math.min(state.view.length, from + rows + 12);
  const want = state.view.slice(from, to);
  if (state.playing && !state.playing.meta) want.unshift(state.playing);
  let added = 0;
  for (const s of want) {
    // 探失败也算「还没到手」，可以再试一次；但别无限重试——坏文件会让 ffprobe 每 0.5 秒起一次
    if (!s.meta && !s.metaPending && !s.url && (s.metaFail || 0) < 3) {
      s.metaPending = true;
      metaQueue.push(s);
      added++;
    }
  }
  if (added) pumpMeta();
  return added;
}

let metaRunning = 0;
function pumpMeta() {
  while (metaRunning < 3 && metaQueue.length) {
    const s = metaQueue.shift();
    metaRunning++;
    probe.probe(FFPROBE, s.path).then((m) => {
      // 失败不能往 song.meta 上一挂就走：kickMeta 看的是 !s.meta，
      // 挂上失败对象等于把这首歌钉死在「读取中…」，之后永不重探（旧注释说的重试根本没发生）。
      if (m && m.ok) { s.meta = m; s.metaFail = 0; }
      else { s.meta = null; s.metaFail = (s.metaFail || 0) + 1; }
      s.metaPending = false;
      metaRunning--;
      state.dirty = true;
      // 元数据到手后，如果之前没匹配到歌词，再匹配一次
      if (state.playing && state.playing.path === s.path && !state.lrc) {
        loadLyricsFor(state.playing);
      }
      pumpMeta();
    }).catch(() => {
      s.meta = null;
      s.metaFail = (s.metaFail || 0) + 1;
      s.metaPending = false;
      metaRunning--;
      pumpMeta();
    });
  }
}

// ---------------- 歌词 ----------------
function rebuildLyricsIndex() {
  state.lyricsIndex = lyrics.buildIndex(lrcDirs);
  state.lyricsReady = true;
  state.dirty = true;
}

// 远程歌的歌词：第一次播时向 share-music 要 `/api/lyrics`，拿到就解析成和本地一样的结构。
// 同一首只问一次（成功/没有都记住），换歌太快时用 path 判断结果是不是还属于当前这首。
const remoteLyrics = new Map();   // path -> parsed | null
function loadLyricsFor(song) {
  if (song && song.lyricUrl) {
    const cached = remoteLyrics.get(song.path);
    if (cached !== undefined) {
      state.lrc = cached && { ...cached, file: null, score: 100 };
      state.dirty = true;
      return;
    }
    state.lrc = null;
    state.dirty = true;
    remoteLib.fetchText(song.lyricUrl).then((text) => {
      const parsed = text === null ? null
        : (() => { const p = lyrics.parseLrc(text, song.name); return p.lines && p.lines.length ? p : null; })();
      remoteLyrics.set(song.path, parsed);
      if (!state.playing || state.playing.path !== song.path) return;
      state.lrc = parsed && { ...parsed, file: null, score: 100 };
      state.dirty = true;
    }).catch((e) => {
      if (state.playing && state.playing.path === song.path) say('歌词加载失败：' + ((e && e.message) || e), 3000);
    });
    return;
  }
  const hit = lyrics.match(song, state.lyricsIndex);
  if (hit) {
    // 浅拷贝：lines 与索引缓存是同一个数组（省一次拷贝）。这里当只读用，
    // 谁要在 state.lrc.lines 上就地排序/过滤，先把数组复制一份，否则会污染缓存里所有引用它的歌。
    state.lrc = { ...hit.parsed, file: hit.file, score: hit.score };
  } else {
    state.lrc = null;
  }
  state.dirty = true;
}


// ---------------- 播放 ----------------
// loadOpts 透传给后端的 load()：{ paused: true } = 载入但不开始出声（启动时用）；
// follow:false = 自动切歌，不要把这个位置的光标拽回正在播放那首
let loadSeq = 0;   // 每次 playSong 自增；await 回来发现不是最新一次，就别再往 state 上写
async function playSong(song, startSec = 0, loadOpts = {}) {
  if (!song) return;
  const gen = ++loadSeq;
  // 换歌前先把上一首听到哪了落盘，这样退出/崩溃都不丢进度
  if (state.playing && state.playing.path !== song.path) savePlayState(true);
  // 上次停在半路的那首歌：第一次播它时从保存的位置接上
  if (!startSec && state.resume && state.resume.path === song.path) {
    startSec = state.resume.position || 0;
    state.resume = null;
  }
  state.playing = song;
  state.loading = true;
  state.lrc = null;
  state.dirty = true;
  if (!song.meta && !song.url) {
    // 同上：探测失败不留在 song.meta 上，否则这首歌永久停在「读取中…」、时长恒为 0
    let m = null;
    // 正常探测不会抛（失败也是 resolve 成 { ok:false }），但别赌：真抛了也不能让播放器卡死
    try { m = await probe.probe(FFPROBE, song.path); } catch { m = null; }
    if (gen !== loadSeq) return;   // 等探测的时候用户又切歌了：这次的结果作废
    if (m && m.ok) { song.meta = m; song.metaFail = 0; }
    else { song.meta = null; song.metaFail = (song.metaFail || 0) + 1; }
    song.metaPending = false;
  }
  if (gen !== loadSeq) return;
  const dur = (song.meta && song.meta.duration) || 0;
  // 自动切歌不拉光标：用户可能正翻到很远的地方找歌，一刷新就被拽回来（和 rescan 的约定一致）
  if (loadOpts.follow !== false) {
    const vi = state.view.findIndex((s) => s.path === song.path);
    if (vi >= 0) state.sel = vi;
  }
  loadLyricsFor(song);
  const src = song.url || song.path;   // 远程库：mpv 直接拉转码流
  // 远程歌首播要等服务器把整首转成 192k mp3（慢的时候十几秒），本地的 4 秒超时不够用
  const opts = { ...loadOpts, timeoutMs: song.url ? 30000 : 4000 };
  try {
    await backend.load(src, dur, startSec, opts);
  } catch (e) {
    if (gen !== loadSeq) return;
    // mpv 失败时把它的 stderr 带出来：不然只看到「管道断开」，分不清是音频驱动还是拉流
    const tail = state.backendName === 'mpv' && backend && backend.stderrTail ? backend.stderrTail() : '';
    const why = ((e && e.message) || String(e)) + (tail ? '（mpv: ' + tail.slice(0, 110) + '）' : '');
    say('播放失败：' + why.slice(0, 140), 8000);
  } finally {
    // 只有最后一次调用才有资格把 loading 放掉，否则会把后面那次载入标记成已完成
    if (gen === loadSeq) state.loading = false;
  }
}

// 调用处统一走这里：playSong 是 async，界面里没人 await，至少要保证 reject 不变成
// unhandledRejection（Node 15+ 会直接结束进程）
function startSong(song, startSec = 0, loadOpts = {}) {
  playSong(song, startSec, loadOpts).catch((e) => say('播放出错：' + ((e && e.message) || e), 5000));
}

function attachBackendHandlers() {
  backend.onEnded = () => {
    if (!state.view.length) { state.dirty = true; return; }
    playNext(1, true);
  };
  backend.onError = (e) => say('播放出错：' + e.message.slice(0, 80), 5000);
}

// ---------------- 播放模式 ----------------
// all 列表循环（默认，播完末首回头；范围就是当前视图＝选中的文件夹） | one 单曲循环 | shuffle 随机（洗牌不重复）
const PLAY_MODES = [
  { id: 'all', label: '循环' },
  { id: 'one', label: '单曲' },
  { id: 'shuffle', label: '随机' },
];

function playModeInfo() {
  return PLAY_MODES.find((m) => m.id === state.playMode) || PLAY_MODES[0];
}

// 纯函数：算出「当前模式按一下 m 之后是什么」，方便单测
function nextPlayModeId(id, dir = 1) {
  const i = PLAY_MODES.findIndex((m) => m.id === id);
  const j = ((i < 0 ? 0 : i) + dir + PLAY_MODES.length) % PLAY_MODES.length;
  return PLAY_MODES[j].id;
}

function cyclePlayMode(dir = 1) {
  state.playMode = nextPlayModeId(state.playMode, dir);
  state.shuffleDeck = [];   // 换模式后重新洗牌
  saveConfig({ playMode: state.playMode });
  const info = playModeInfo();
  say(`播放模式：${info.label}${info.id === 'one' ? '（播完重播这首）' : ''}`, 1600);
  state.dirty = true;
  return info;
}

// 洗一叠下标牌：当前这首压到牌堆最底，保证不会立刻重播自己
function refillShuffleDeck(cur) {
  const deck = [];
  for (let i = 0; i < state.view.length; i++) deck.push(i);
  for (let i = deck.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [deck[i], deck[j]] = [deck[j], deck[i]];
  }
  if (cur >= 0) {
    const k = deck.indexOf(cur);
    if (k >= 0) { deck.splice(k, 1); deck.push(cur); }
  }
  state.shuffleDeck = deck;
  return deck;
}

// 算出下一条要播的下标；-1 只在「视图为空」时出现（已经没有「播到底就停」的模式了）
// fromEnd=true 是播完自动切，false 是手动 n/p
function nextIndex(delta, fromEnd = false) {
  const n = state.view.length;
  if (!n) return -1;
  let cur = state.view.findIndex((s) => state.playing && s.path === state.playing.path);
  if (cur < 0) cur = state.sel;
  const mode = state.playMode;

  if (mode === 'one' && fromEnd) return cur;

  if (mode === 'shuffle') {
    if (!state.shuffleDeck.length) refillShuffleDeck(cur);
    if (n === 1) return 0;
    // 往前往后都从牌堆里抽；抽到自己就再抽一张
    for (let t = 0; t < 3; t++) {
      const pick = state.shuffleDeck.pop();
      if (pick === undefined) break;
      if (pick !== cur) return pick;
    }
    return cur;
  }

  const next = cur + delta;
  // 越界就绕到另一头 —— 这就是「列表循环」，范围由 state.view 决定（＝当前分类 / 搜索结果）
  if (next < 0) return n - 1;
  if (next >= n) return 0;
  return next;
}

function playNext(delta, fromEnd = false) {
  if (!state.view.length) return;
  const i = nextIndex(delta, fromEnd);
  if (i < 0) {
    say('这个列表里已经没歌可切了', 2000);
    state.dirty = true;
    return;
  }
  if (!state.view[i]) return;
  // fromEnd（播完自动切）不移动光标；手动 n/p 才跟过去
  startSong(state.view[i], 0, { follow: !fromEnd });
}

// ---------------- 渲染（实现在 lib/render.js） ----------------
// backend 会被整体替换，每次进渲染前同步一次引用
function live() { R.setLive(state, backend, opts, playModeInfo); }
function render() { live(); R.render(); }
function renderHelp(cols) { live(); return R.renderHelp(cols); }
function helpItems() { live(); return R.helpItems(); }
function drawFrame(l) { live(); return R.drawFrame(l); }
function resetFrame() { R.resetFrame(); }
function progressBar(pos, dur, w) { return R.progressBar(pos, dur, w); }
function progressLine(cols, pos, dur) { live(); return R.progressLine(cols, pos, dur); }
function currentLrcIndex(pos) { live(); return R.currentLrcIndex(pos); }
function setFullRedraw(v) { R.setFullRedraw(v); }

// ---------------- 按键 ----------------
const KEY = {
  up: '\x1b[A', down: '\x1b[B', right: '\x1b[C', left: '\x1b[D',
  home: '\x1b[H', end: '\x1b[F', pgup: '\x1b[5~', pgdn: '\x1b[6~',
  ctrlC: '\x03', enter: '\r', esc: '\x1b',
};

function seekBy(delta) {
  if (!backend || !backend.file) return;
  const dur = backend.duration || 0;
  const target = Math.max(0, Math.min(dur ? dur - 0.1 : 1e9, backend.position + delta));
  backend.seek(target, { commit: true });
  say(`${delta > 0 ? '快进' : '快退'} ${Math.abs(delta)}s`, 900);
}

// 倍速：mpv 运行时 set_property speed
const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];
function changeSpeed(dir) {
  if (!backend || typeof backend.setSpeed !== 'function') {
    say('当前后端不支持倍速（需要 mpv / mpv.net）', 2600);
    return;
  }
  const cur = backend.speed || 1;
  let i = SPEEDS.findIndex((s) => Math.abs(s - cur) < 0.01);
  if (i < 0) i = SPEEDS.indexOf(1);
  i = Math.max(0, Math.min(SPEEDS.length - 1, i + dir));
  const v = backend.setSpeed(SPEEDS[i]);
  state.speed = v;
  say(v === 1 ? '恢复正常速度' : `倍速 ${v}x`, 1200);
}

// 搜索输入模式：可打印字符进过滤条件，回车确认、Esc 取消、退格删除
function handleSearchKey(buf) {
  if (buf === KEY.enter) { state.inputMode = false; say(`过滤：${state.filter || '（无）'}`, 1200); state.dirty = true; return; }
  if (buf === KEY.esc) { state.inputMode = false; state.filter = ''; applyFilter(); state.dirty = true; return; }
  // 按码点删，不按 UTF-16 码元删：退格切掉半个 emoji 会留下孤立代理对，屏幕上是个方块
  if (buf === '\x7f' || buf === '\b') { state.filter = [...state.filter].slice(0, -1).join(''); applyFilter(); state.dirty = true; return; }
  if (buf.length === 1 && buf >= ' ') { state.filter += buf; applyFilter(); state.dirty = true; return; }
}

// 全局键：退出 / 播停 / 切视图。返回 true 表示这个键已经处理掉
function handleGlobalKey(buf) {
  switch (buf) {
    case 'q': case KEY.ctrlC: quit(); return true;
    case ' ':
      // 载入那几百毫秒里 backend.file 还是上一首，这时 toggle 会操作错歌
      if (state.loading) { say('正在载入，请稍等…', 900); state.dirty = true; return true; }
      // 已经载入就切换播放/暂停；还没开始（比如刚启动）就先播选中这首
      if (backend && backend.file) backend.toggle();
      else if (state.view[state.sel]) startSong(state.view[state.sel], 0);
      state.dirty = true;
      return true;
    case KEY.esc: state.viewMode = state.viewMode === 'list' ? 'lyrics' : 'list'; state.dirty = true; return true;
    default: return false;
  }
}

// 方向键 / PgUp / PgDn / Home / End：只动选中行或播放位置
function handleNavKey(buf) {
  switch (buf) {
    case KEY.up: state.sel = Math.max(0, state.sel - 1); state.dirty = true; return true;
    case KEY.down: state.sel = Math.max(0, Math.min(state.view.length - 1, state.sel + 1)); state.dirty = true; return true;
    case KEY.right: seekBy(5); return true;
    case KEY.left: seekBy(-5); return true;
    case KEY.pgup: state.sel = Math.max(0, state.sel - 10); state.dirty = true; return true;
    case KEY.pgdn: state.sel = Math.max(0, Math.min(state.view.length - 1, state.sel + 10)); state.dirty = true; return true;
    case KEY.home: state.sel = 0; state.dirty = true; return true;
    case KEY.end: state.sel = Math.max(0, state.view.length - 1); state.dirty = true; return true;
    default: return false;
  }
}

// 其余单键动作：倍速、分类、切歌、模式、音量、重播
function handleActionKey(buf) {
  switch (buf) {
    case '<': case ',': changeSpeed(-1); savePlayState(); break;
    case '>': case '.': changeSpeed(1); savePlayState(); break;
    case '[': cycleDir(-1); break;
    case ']': cycleDir(1); break;
    case 'j': state.sel = Math.max(0, Math.min(state.view.length - 1, state.sel + 1)); state.dirty = true; break;
    case 'l': case 'L': state.viewMode = state.viewMode === 'list' ? 'lyrics' : 'list'; savePlayState(true); state.dirty = true; break;
    case 'k': state.sel = Math.max(0, state.sel - 1); state.dirty = true; break;
    case 'n': playNext(1); break;
    case 'p': playNext(-1); break;
    case 'r': switchLib(); break;
    case 'm': cyclePlayMode(1); break;
    case 'M': cyclePlayMode(-1); break;
    case 'g': state.sel = 0; state.dirty = true; break;
    case 'G': state.sel = Math.max(0, state.view.length - 1); state.dirty = true; break;
    case '/': state.inputMode = true; state.dirty = true; break;
    // backend 为 null 只可能出现在测试/库模式里，但别让一个按键就抛异常
    // 100% 以下 5 一格，100% 以上 10 一格（200% 靠 5 一格要点 20 下）
    case '+': case '=': {
      if (!backend) break;
      backend.setVolume(backend.volume + (backend.volume >= 100 ? 10 : 5));
      say(`音量 ${backend.volume}%`, 900);
      savePlayState();
      break;
    }
    case '-': case '_': {
      if (!backend) break;
      backend.setVolume(Math.max(0, backend.volume - (backend.volume > 100 ? 10 : 5)));
      say(`音量 ${backend.volume}%`, 900);
      savePlayState();
      break;
    }
    case 'e': {
      if (!backend) break;
      state.eqPanel = { sel: 0 };
      state.dirty = true;
      break;
    }
    case '\r': case '\n':
      if (state.view[state.sel]) startSong(state.view[state.sel], 0);
      break;
    default: break;
  }
}

// 按键入口：输入模式优先，然后全局键 → 导航键 → 其余动作
function handleKey(buf) {
  if (state.inputMode) return handleSearchKey(buf);
  // 面板打开时吞掉其余键，但 q / Ctrl+C 仍然能退出
  if (state.eqPanel && buf !== 'q' && buf !== KEY.ctrlC) {
    handleEqPanelKey(buf);
    return;
  }
  if (handleGlobalKey(buf)) return;
  if (handleNavKey(buf)) return;
  handleActionKey(buf);
}

// 吞掉未知转义序列，避免误触
function splitKeys(chunk) {
  const keys = [];
  let i = 0;
  const seqs = [KEY.pgup, KEY.pgdn, KEY.up, KEY.down, KEY.left, KEY.right, KEY.home, KEY.end];
  while (i < chunk.length) {
    let matched = false;
    if (chunk[i] === '\x1b') {
      for (const sq of seqs) {
        if (chunk.startsWith(sq, i)) { keys.push(sq); i += sq.length; matched = true; break; }
      }
      if (matched) continue;
      // 只吞掉 ESC [ ... 这种 CSI 序列（Ctrl+方向键之类，本程序不认）。
      // 不能把它当成单独的 Esc 发出去——否则按 Ctrl+→ 会意外切视图、按完再多吃一个字符。
      if (chunk[i + 1] === '[') {
        let j = i + 2;
        while (j < chunk.length && /[0-9;?]/.test(chunk[j])) j++;
        i = j < chunk.length ? j + 1 : j;   // 连终止字母一起吞掉
        continue;
      }
      // 单独一个 Esc（或 Esc 后跟普通字符）：Esc 本身有效，后面的字符照常处理
      keys.push('\x1b');
      i++;
      continue;
    }
    keys.push(chunk[i]);
    i++;
  }
  return keys;
}

// ---------------- 主循环 ----------------
let lastMetaKick = 0;
let lastIdleRender = 0;
let renderErrorLogged = false;   // 渲染异常只报一次，别把终端刷满
let lyricsBuilding = false;
function tick() {
  const now = Date.now();
  // 画面只在「有变化 / 正在播放 / 消息还没过期」时重算；暂停时不再空转
  const playing = backend && backend.state === 'playing';
  const msgAlive = state.message && now < state.messageAt;
  if (state.dirty || playing || msgAlive || now - lastIdleRender > 1000) {
    if (!state.dirty && !playing && !msgAlive) lastIdleRender = now;
    try { render(); renderErrorLogged = false; } catch (e) {
      // 渲染异常不致命，但第一次得留条线索：否则接缝出问题时只是一直不刷新，查不出来
      if (!renderErrorLogged) {
        renderErrorLogged = true;
        console.error('渲染出错: ' + ((e && e.message) || e));
      }
    }
  }
  // 歌词索引还没建：等这一帧画完再建（不然这 120ms 会顶在首帧前面）
  if (!state.lyricsReady && !lyricsBuilding && opts.dir) {
    lyricsBuilding = true;
    setTimeout(() => {
      lyricsBuilding = false;
      rebuildLyricsIndex();
      const s = state.playing;
      if (s) loadLyricsFor(s);
    }, 0);
  }
  // 元数据每 0.5 秒补一次可见窗口（滚动后自然会把新露出的几首探掉）
  if (now - lastMetaKick > 500) { lastMetaKick = now; kickMeta(); }
  savePlayState();   // 内部 10 秒节流，退出时再强制写一次
}

function watchDirs() {
  if (!opts.dir) return;   // 没有本地库可监视
  const optsFs = { recursive: opts.recursive };
  try {
    watcher = fs.watch(opts.dir, optsFs, (evt, filename) => {
      // .lrc 交给下面的 lrcWatcher。歌词目录常常就放在曲库子目录里，不在这里滤掉的话，
      // 每存一次歌词都要重扫整个曲库。filename 各平台不保证有，没有就照常重扫（安全兜底）。
      if (filename && /\.lrc$/i.test(filename)) return;
      debounceRescan();
    });
    watcher.on('error', () => {});
  } catch {
    try { watcher = fs.watch(opts.dir, () => debounceRescan()); } catch { /* 不支持就不监视 */ }
  }
  for (const d of lrcDirs) {
    try {
      lrcWatcher = fs.watch(d, { recursive: true }, () => { debounceLrc(); });
      lrcWatcher.on('error', () => {});
      // 只盯第一个能盯上的目录（避免句柄过多），但要让用户知道其余目录不会热更新，
      // 否则存了 .lrc 没反应，还以为坏了
      if (lrcDirs.length > 1) say('歌词热更新只监视 ' + d + '，其余目录重启后生效', 4000);
      break;
    } catch { /* ignore */ }
  }
}

let rescanTimer = null;
function debounceRescan() {
  if (rescanTimer) clearTimeout(rescanTimer);
  rescanTimer = setTimeout(() => {
    rescanTimer = null;
    const before = state.songs.length;
    rescan(true);
    const after = state.songs.length;
    if (after !== before) say(`库已更新：${before} → ${after} 首`, 2000);
  }, 400);
}

let lrcTimer = null;
function debounceLrc() {
  if (lrcTimer) clearTimeout(lrcTimer);
  lrcTimer = setTimeout(() => {
    lrcTimer = null;
    rebuildLyricsIndex();
    // 无条件重读：正在听的那首歌，改完 .lrc 保存就该立刻看到新歌词，而不是等切歌。
    // 旧逻辑只在「原本没有歌词」时才重读，改时间轴等于白改（界面一直是旧的那份）。
    if (state.playing) loadLyricsFor(state.playing);
    say(`歌词库已更新：${state.lyricsIndex.length} 个`, 1500);
  }, 400);
}

let cleaned = false;
let tuiActive = false;
function cleanup() {
  if (cleaned) return;
  cleaned = true;
  try { if (timer) clearInterval(timer); } catch {}
  try { if (watcher) watcher.close(); } catch {}
  try { if (lrcWatcher) lrcWatcher.close(); } catch {}
  try { if (backend) backend.dispose(); } catch {}
  try { probe.flushNow(); } catch { /* 缓存写不进去也不影响退出 */ }
  try {
    if (process.stdin.isTTY) process.stdin.setRawMode(false);
  } catch {}
  // 只有在 TUI 里接管过屏幕才需要还原，否则会把转义序列漏给管道输出
  if (tuiActive) {
    try { process.stdout.write(U.showCursor + U.leaveAlt); } catch {}
  }
}

function quit() {
  savePlayState(true);   // 记住听到哪、音量、倍速、当前视图
  cleanup();
  process.exit(0);
}

// ---------------- 渲染自检 / 自检（实现在 lib/selftest.js） ----------------
function selftestCtx() {
  return { state, opts, lrcDirs, backend, FFPROBE, rescan, watchDirs, cleanup, loadLyricsFor, render, setFullRedraw };
}

// ---------------- 入口 ----------------
const FFPROBE = findTool('ffprobe');

// ---------------- 配置（记住默认音乐目录，双击 play.cmd 就不用再输路径） ----------------
// 读写实现在 lib/config.js；这里只把 state 和「当前 backend」接给它
// （bindRuntime 在 backend 声明之后调用，见上面的变量区）

// --show-config / --set-dir / --help：一次性参数，处理完直接退出进程
function handleOneShotOptions() {
  if (opts.showConfig) {
    console.log(JSON.stringify(loadConfig(), null, 2));
    process.exit(0);
  }
  if (opts.setDir) {
    const d = path.resolve(opts.setDir);
    // existsSync 通过之后 statSync 仍可能因为权限/竞态抛错，别让它裸着炸
    let okDir = false;
    try { okDir = fs.statSync(d).isDirectory(); } catch { okDir = false; }
    if (!okDir) { console.error('不是有效目录: ' + d); process.exit(1); }
    if (!saveConfig({ musicDir: d })) process.exit(1);
    console.log('默认音乐目录已设为：' + d);
    console.log('以后直接运行 node player.js（或双击 play.cmd）就会用它。');
    process.exit(0);
  }
  if (opts.setRemote) {
    if (!opts.remoteToken) { console.error('用 --set-remote 时还要给 --remote-token <token>'); process.exit(1); }
    const u = String(opts.setRemote);
    if (!/^https?:\/\//i.test(u)) { console.error('远程地址要以 http:// 或 https:// 开头: ' + u); process.exit(1); }
    const patchRemote = { remoteBase: u.replace(/\/+$/, ''), remoteToken: opts.remoteToken };
    if (opts.remoteBitrate) patchRemote.remoteBitrate = opts.remoteBitrate;
    if (!saveConfig(patchRemote)) process.exit(1);
    console.log('远程库已设为：' + u);
    if (opts.remoteBitrate) console.log('远程转码码率：' + opts.remoteBitrate + ' kbps');
    console.log('以后直接运行 tp，本地库和远程库都在；按 r 在两者之间切换。');
    process.exit(0);
  }
  if (opts.help) {
    console.log('term-player —— 终端音乐播放器（零依赖 Node，需要 mpv 与 ffprobe）');
    console.log('');
    console.log('用法: node player.js [音乐目录] [选项]');
    console.log('');
    console.log('  --lyrics <目录> / -l    额外的歌词目录，可以给多次');
    console.log('  --no-recursive          只扫一层，不进子文件夹');
    console.log('  --volume <0-600> / -v   音量，默认 80（上限看 --volume-max）');
    console.log('  --volume-max <100-600>  音量上限，默认 200（100 以上是数字增益，会放大底噪）');
    console.log('  --eq <on|off>           启动时打开/关闭均衡器（运行中按 e 打开面板）');
    console.log('  --eq-gains <10 个数>    10 段增益 dB（31/62/125/250/500/1k/2k/4k/8k/16k，±12）');
    console.log('  --eq-preamp/--eq-bass/--eq-treble <dB>   前置增益 / 低音 / 高音（±12）');
    console.log('  --eq-limit              打开限幅器（防大增益削波）');
    console.log('  --start <秒> / -s       从第几秒开始');
    console.log('  --mode <all|one|shuffle> / -m   播放模式：循环 / 单曲 / 随机');
    console.log('  --mpv <路径>            指定 mpv / mpv.net 可执行文件');
    console.log('  --ao <名字>             指定 mpv 音频输出（Termux 上可试 aaudio / opensles / audiotrack）');
    console.log('  --lyrics-lines <行数>   固定歌词区高度');
    console.log('  --set-dir <目录>        记住默认音乐目录，以后直接 node player.js');
    console.log('  --remote <URL>          连远程库（share-music 服务），和本地库并存，按 r 切换');
    console.log('  --remote-token <token>  远程库的访问 token');
    console.log('  --remote-bitrate <kbps> 远程转码码率（64-320，默认按服务端 192k）');
    console.log('  --no-remote-mp3         远程直接播原文件（默认拉转码流，省流量）');
    console.log('  --set-remote <URL>      把远程库记进配置（配合 --remote-token）');
    console.log('  --show-config           打印当前配置');
    console.log('  --forget                忘掉上次播放进度（其它配置不变）');
    console.log('  --selftest              非交互自检：扫描 / 元数据 / 后端');
    console.log('  --rendertest            渲染一帧并检查有没有超宽行');
    console.log('');
    console.log('运行中按键:');
    console.log('  空格 播/停   ↑↓ kj 选曲   Enter 播放   ←→ 快退/快进 5s   <> 倍速');
    console.log('  n/p 切歌   m/M 播放模式   [ ] 分类   +/- 音量   / 搜索   l 列表   q 退出');
    process.exit(0);
  }
}

// 配置里的值填进 opts / state：命令行永远优先于配置
function mergeConfigIntoOpts(cfg) {
  if (!opts.dir && typeof cfg.musicDir === 'string' && cfg.musicDir) opts.dir = cfg.musicDir;
  if (!opts.ao && typeof cfg.ao === 'string' && cfg.ao) opts.ao = cfg.ao;
  if (!opts.lyricsDirs.length && Array.isArray(cfg.lyricsDirs) && cfg.lyricsDirs.length) {
    opts.lyricsDirs = cfg.lyricsDirs.slice();
  }
  // 播放模式：命令行 > 配置 > 默认顺序
  const modeFrom = opts.playMode || cfg.playMode;
  if (PLAY_MODES.some((m) => m.id === modeFrom)) state.playMode = modeFrom;
  // 音量 / 倍速 / 视图：命令行没给就用上次记住的
  if (!opts.volumeMaxSet && Number.isFinite(cfg.volumeMax)) {
    opts.volumeMax = Math.max(100, Math.min(600, Math.round(cfg.volumeMax)));
  }
  if (!opts.volumeSet && Number.isFinite(cfg.volume)) opts.volume = cfg.volume;
  // 具体能到多少，要等 volumeMax 定下来之后再钳（配置里可能存过 300%、命令行又给了 130 上限）
  opts.volume = Math.max(0, Math.min(opts.volumeMax, Math.round(opts.volume)));
  if (!opts.eqOnSet && typeof cfg.eqOn === 'boolean') opts.eqOn = cfg.eqOn;
  if (!opts.eqGainsSet && Array.isArray(cfg.eqGains)) opts.eqGains = EQ.normalizeGains(cfg.eqGains);
  if (!opts.eqPreampSet && Number.isFinite(cfg.eqPreamp)) opts.eqPreamp = EQ.clampGain(cfg.eqPreamp);
  if (!opts.eqBassSet && Number.isFinite(cfg.eqBass)) opts.eqBass = EQ.clampGain(cfg.eqBass);
  if (!opts.eqTrebleSet && Number.isFinite(cfg.eqTreble)) opts.eqTreble = EQ.clampGain(cfg.eqTreble);
  if (!opts.eqLimitSet && typeof cfg.eqLimit === 'boolean') opts.eqLimit = cfg.eqLimit;
  state.eqOn = opts.eqOn === true;
  state.eqGains = EQ.normalizeGains(opts.eqGains);
  state.eqPreamp = EQ.clampGain(opts.eqPreamp);
  state.eqBass = EQ.clampGain(opts.eqBass);
  state.eqTreble = EQ.clampGain(opts.eqTreble);
  state.eqLimit = opts.eqLimit === true;
  if (Number.isFinite(cfg.speed) && cfg.speed >= 0.25 && cfg.speed <= 4) state.speed = cfg.speed;
  if (cfg.viewMode === 'list' || cfg.viewMode === 'lyrics') state.viewMode = cfg.viewMode;
  // 上次停在哪个分类就还回哪个（非字符串一律忽略，防止配置被手工改坏）
  if (typeof cfg.dirFilter === 'string' && cfg.dirFilter) state.dirFilter = cfg.dirFilter;
  // 远程库：命令行没给就用配置里记的
  if (!opts.remote && typeof cfg.remoteBase === 'string' && cfg.remoteBase) opts.remote = cfg.remoteBase;
  if (!opts.remoteToken && typeof cfg.remoteToken === 'string' && cfg.remoteToken) opts.remoteToken = cfg.remoteToken;
  if (!opts.remoteBitrate && Number(cfg.remoteBitrate) > 0) opts.remoteBitrate = Number(cfg.remoteBitrate);
}

// 目录：命令行 > 配置 > 在终端里问一句；问出来的存进配置
async function ensureMusicDir() {
  if (!opts.dir && opts.remote) return;   // 只配了远程库，没有本地目录要查
  if (!opts.dir) {
    if (!process.stdin.isTTY) {
      console.log('用法: node player.js <音乐目录> [--lyrics <歌词目录>]... [--no-recursive] [--volume 80] [--start 秒]');
      console.log('第一次用：把路径换成你的音乐文件夹，执行下面这一行（只需一次，之后直接 node player.js）');
      console.log('  node player.js "<你的音乐目录>" --set-dir "<你的音乐目录>"');
      process.exit(1);
    }
    opts.dir = await askForDir();
    if (!opts.dir) { console.error('没有指定目录'); process.exit(1); }
    // 这次是问出来的，就记成默认目录，下次直接启动
    if (saveConfig({ musicDir: opts.dir })) {
      console.log(`已记住默认目录：${opts.dir}（下次直接运行即可，改的话用 --set-dir）`);
    }
  }
  let st;
  try { st = fs.statSync(opts.dir); } catch {
    console.error('目录不存在: ' + opts.dir);
    process.exit(1);
  }
  if (!st.isDirectory()) { console.error('不是目录: ' + opts.dir); process.exit(1); }
}

// 唯一后端：mpv。找不到就给出可直接照抄的安装命令。
function createBackend() {
  const mpvExe = findMpv(opts.mpv);
  if (!mpvExe) {
    console.error('没找到 mpv —— term-player 现在只支持 mpv 后端。');
    console.error('  Windows: winget install --id shinchiro.mpv');
    console.error('  Debian/Ubuntu: sudo apt install mpv');
    console.error('  Termux: pkg install mpv');
    console.error('  也可以把 mpv 放到 PATH，或用 --mpv <路径> 指定。');
    process.exit(1);
  }
  backend = new MpvBackend({
    exe: mpvExe, volume: opts.volume, volumeMax: opts.volumeMax, ao: opts.ao,
    eqOn: state.eqOn, eqGains: state.eqGains, eqPreamp: state.eqPreamp,
    eqBass: state.eqBass, eqTreble: state.eqTreble, eqLimit: state.eqLimit,
  });
  state.backendName = 'mpv';
  attachBackendHandlers();
  // 上次记住的倍速直接应用
  if (state.speed && state.speed !== 1) {
    try { backend.setSpeed(state.speed); } catch { /* 记错了就算了 */ }
  }
}

// 进 TUI：接管终端、接键盘、启动主循环
function startTui(rt) {
  tuiActive = true;
  process.stdout.write(U.enterAlt + U.hideCursor + U.clear);
  process.stdin.setRawMode(true);
  process.stdin.resume();
  process.stdin.setEncoding('utf8');
  process.stdin.on('data', (chunk) => {
    for (const k of splitKeys(chunk)) handleKey(k);
  });
  process.stdout.on('resize', () => { resetFrame(); state.dirty = true; });

  // 启动就载入，但**先不播**：停在上次那个位置（或 0）的暂停状态，
  // 按空格才开始出声 —— 免得一开窗口就突然放歌。
  if (state.view.length) startSong(state.view[rt.index] || state.view[0], opts.start || 0, { paused: true });

  watchDirs();
  state.dirty = true;
  timer = setInterval(tick, 50);   // 20fps，配合差分重绘，歌词逐字高亮才跟得上
  tick();
}

async function main() {
  opts = parseArgs(process.argv.slice(2));
  handleOneShotOptions();          // --show-config / --set-dir / --help 在这里处理完就退出

  const cfg = loadConfig();
  mergeConfigIntoOpts(cfg);

  if (opts.forget) {
    if (!saveConfig({ last: null })) process.exit(1);
    console.log('已忘掉上次播放进度（其它配置不变）');
    process.exit(0);
  }

  // 远程库：配了就在后台抓（见 startTui 之后），不阻塞启动

  await ensureMusicDir();

  lrcDirs = opts.dir ? resolveLyricDirs(opts.dir) : [];
  // 元数据磁盘缓存：放在 config.json 旁边，删掉也不影响功能（只是下次要重探）
  try { probe.openDisk(path.join(__dirname, 'meta-cache.json')); } catch { /* 没有也能跑 */ }

  createBackend();
  // 歌词索引要读全库 .lrc（188 个约 120ms），是启动大头。TUI 模式下挪到首帧之后，
  // 先把界面亮出来；rendertest/selftest 不是交互使用，仍旧当场建好（它们要用歌词断言）。
  if (opts.dir) {
    if (opts.rendertest || opts.selftest) rebuildLyricsIndex();
    else state.lyricsReady = false;
  }

  // 自检/排版测试是工具，不是用户在用：别把伪造的播放进度写进用户的 config.json
  if (opts.rendertest || opts.selftest) CFG.setPersist(false);

  if (opts.rendertest) { SELFTEST.rendertest(selftestCtx()); return; }
  if (opts.selftest) { SELFTEST.selftest(selftestCtx()); return; }

  if (!process.stdin.isTTY) {
    console.error('需要在交互式终端里运行（或用 --selftest 做非交互自检）');
    console.error('双击 play.cmd，或在 Windows Terminal / PowerShell 窗口里跑 node player.js');
    process.exit(1);
  }

  rescan(false);
  // 只有远程库（没配本地目录或本地目录空）时直接进远程
  if (!state.localSongs.length && state.remoteSongs.length) {
    state.lib = 'remote';
    state.songs = state.remoteSongs;
    rebuildDirs();
    applyFilter();
  }
  state.sel = 0;
  // 恢复上次：回到那首歌、那个位置（--start 优先）
  const rt = resumeTarget(state.view, cfg.last, opts.startSet ? opts.start : null);
  state.sel = rt.index;
  if (rt.found && rt.pos > 0) {
    state.resume = { path: state.view[rt.index].path, position: rt.pos };
    say(`上次停在 ${U.fmtTime(rt.pos)}，从这里接着放`, 5000);
  }
  startTui(rt);
  // 远程库放到后台抓：启动不被网络拖住，按 r 时通常已经就绪；
  // 本地库为空时，连上后 loadRemoteLibrary 会自动切过去
  if (opts.remote) loadRemoteLibrary();
}

// 作为库被 require 时导出内部件，供零依赖单元测试用；直接运行才启动 TUI
if (require.main === module) {
  process.on('uncaughtException', (e) => { cleanup(); console.error(e); process.exit(1); });
  process.on('SIGINT', () => quit());
  process.on('SIGTERM', () => quit());
  process.on('exit', () => { try { cleanup(); } catch {} });
  main().catch((e) => { cleanup(); console.error(e); process.exit(1); });
} else {
  module.exports = {
    parseArgs,
    state,
    KEY,
    splitKeys,
    handleKey,
    render,
    renderHelp,
    resetFrame,
    setFullRedraw,
    drawFrame,
    selftestCtx,   // 供单测断言字段完整性（少一个只会让 --selftest 崩，很难发现）
    progressBar,
    cycleDir,
    switchLib,
    rebuildDirs,
    inDir,
    rescan,
    songLabel,
    displayName,
    applyFilter,
    loadLyricsFor,
    currentLrcIndex,
    rebuildLyricsIndex,
    playSong,
    playNext,
    seekBy,
    nextIndex,
    nextPlayModeId,
    cyclePlayMode,
    refillShuffleDeck,
    helpItems,
    PLAY_MODES,
    playStateRecord,
    savePlayState,
    resumeTarget,
    progressLine,
    tick,
    kickMeta,
    setPersist: CFG.setPersist,
    resolveLyricDirs,
    say,
    setOpts: (o) => { opts = o; },
    getOpts: () => opts,
    setLyricDirs: (d) => { lrcDirs = d; },
    setBackend: (b) => { backend = b; },
    getBackend: () => backend,

  };
}
