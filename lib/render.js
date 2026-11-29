'use strict';
// 终端渲染：一帧的构造、差分重绘、进度条、歌词区、列表区。
// 只读 state / backend / opts（由 player.js 的 setLive 同步），不改它们。
const path = require('path');
const U = require('./ui');
const EQ = require('./eq');
const EQ_ITEMS = EQ.ITEMS;   // 控件表在 lib/eq.js 里只有一份，别每帧重建
const { songLabel, songArtist, fmtInfo } = require('./format');

// backend 会被整体替换，所以每次进渲染前重新同步引用
let state = null;
let backend = null;
let opts = null;
// helpItems 要显示当前播放模式；player.js 在 setLive 时把它传进来
let playModeInfo = () => ({ id: 'all', label: '循环' });
function setLive(s, b, o, pm) { state = s; backend = b; opts = o; if (pm) playModeInfo = pm; }

// 把带颜色的串补空格到指定显示宽度。U.width 会把 ESC 序列的字符也算进去，
// 所以先剥颜色再量，否则右栏会被推走几列（并排三栏全靠它对齐）。
function padVisible(s, w) {
  const cur = U.width(U.stripAnsi(s));
  return cur >= w ? s : s + ' '.repeat(w - cur);
}

// 兜底裁到可见宽度：保留转义序列（不占列），按显示宽度累计到 max 就停。
// 用在最上面那行「标题 + 提示」和进度条——它们由固定字串拼出来，极端窄屏/超长消息
// 仍可能超宽，不能靠调用方逐处算预算。
function clipVisible(s, max) {
  if (!s || max <= 0) return '';
  let out = '';
  let w = 0;
  for (let i = 0; i < s.length;) {
    if (s[i] === '\x1b' && s[i + 1] === '[') {
      let j = i + 2;
      while (j < s.length && !/[a-zA-Z]/.test(s[j])) j++;
      j = Math.min(s.length, j + 1);
      out += s.slice(i, j);
      i = j;
      continue;
    }
    const cw = U.width(s[i]);
    if (w + cw > max) return out + U.C.reset;
    out += s[i];
    w += cw;
    i++;
  }
  return out;
}

function currentLrcIndex(pos) {
  const L = state.lrc && state.lrc.lines;
  if (!L || !L.length) return -1;
  let lo = 0, hi = L.length - 1, ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (L[mid].t <= pos) { ans = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return ans;
}

// ---------------- 渲染 ----------------
// 进度条：实心块 + 脉动播放头，比细线显眼
function progressBar(pos, dur, w) {
  const C = U.C;
  const ratio = dur > 0 ? Math.min(1, Math.max(0, pos / dur)) : 0;
  const width = Math.max(4, w);   // 调用方已经缩到放得下，这里不要再抬宽度，否则窄屏整行超宽
  const filled = Math.round(ratio * width);
  const pulse = ['█', '▓', '▒'][Math.floor(Date.now() / 350) % 3];
  let s = '';
  if (filled > 0) {
    s += C.fg(44) + '█'.repeat(Math.max(0, filled - 1));
    s += C.bold + C.fg(51) + (dur > 0 ? pulse : '█') + C.reset;
    if (filled < width) s += C.fg(236) + '─'.repeat(width - filled) + C.reset;
  } else {
    // 0% 时播放头占用 1 列，剩余必须减 1，否则整条会宽一格
    s += C.fg(52) + (dur > 0 ? pulse : '▏') + C.reset;
    s += C.fg(236) + '─'.repeat(Math.max(0, width - 1)) + C.reset;
  }
  return s;
}

// 当前库的根节点叫什么：本地是「全部」，远程库就是「远程库」
function rootName() {
  return state.lib === 'remote' ? '远程库' : '全部';
}

// 分类项的选中态（平铺条和树共用）：选中反显，其余灰色
function dirChip(plain, active) {
  const C = U.C;
  return active
    ? C.bg(24) + C.bold + C.fg(195) + plain + C.reset
    : C.fg(245) + plain + C.reset;
}

// 分类导航条（平铺）：全部 · 流行 96 · 摇滚 58 …，当前分类反显。
// 只在分类多到树放不下时退回用它；正常走下面的 renderDirTree。
function renderDirBar(cols) {
  const C = U.C;
  const items = [{ name: null, count: state.songs.length }].concat(state.dirs);
  let line = ' ';
  let used = 1;
  const sepPlain = '  ·  ';
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    const label = it.name === null ? `${rootName()} ${it.count}` : `${it.name} ${it.count}`;
    const plain = ` ${label} `;
    const need = U.width(plain) + (i > 0 ? U.width(sepPlain) : 0);
    if (used + need > cols - 2 && i > 0) {
      line += C.fg(238) + ' …' + C.reset;
      break;
    }
    if (i > 0) { line += C.fg(238) + sepPlain + C.reset; used += U.width(sepPlain); }
    const active = state.dirFilter === it.name;
    line += dirChip(plain, active);
    used += U.width(plain);
  }
  return line;
}

// 分类树的数据：全部 → 一级文件夹 → 二级文件夹 …
// 分类本身就是一串路径（中V\眠），平铺成「中V 158 · 中V\眠 4」看不出谁是谁的子目录，
// 所以按树排：父分类在上、子分类缩进，├─/└─ 表示同级里的先后。
// lastChild 用来决定最后一个孩子画 └─，以及每层祖先前缀画「│」还是空格；
// state.dirs 已是 DFS 序，所以「同一父下的最后一个」= 该父后面第一个不同父之前的那一个。
function dirTreeItems() {
  // 根节点的名字跟着当前库走：本地叫「全部」，远程叫「远程库」
  const items = [{ name: null, count: state.songs.length, prefix: '', label: `${rootName()} ${state.songs.length}` }];
  const parentOf = (n) => {
    const i = n.lastIndexOf(path.sep);
    return i < 0 ? null : n.slice(0, i);
  };
  const lastChild = new Map();
  for (const d of state.dirs) lastChild.set(parentOf(d.name), d.name);
  for (const d of state.dirs) {
    const segs = d.name.split(path.sep);
    let prefix = '';
    for (let i = 1; i < segs.length; i++) {
      const anc = segs.slice(0, i).join(path.sep);
      prefix += lastChild.get(parentOf(anc)) === anc ? '   ' : '│  ';
    }
    prefix += lastChild.get(parentOf(d.name)) === d.name ? '└─' : '├─';
    items.push({ name: d.name, count: d.count, prefix, label: `${segs[segs.length - 1]} ${d.count}` });
  }
  return items;
}

// 树形分类区：一行一个分类，纯竖排。宽度由调用方给（列表视图里它只占左栏），
// 所以长名字按左栏宽度截断；层数深到窄屏放不下时，树线自己先让位（只留省略号）。
// 分类多到会被正文挤没时返回 null，由调用方退回单行导航条：树再好看也不能吃掉正文。
function renderDirTree(items, cols, rows) {
  const C = U.C;
  // 预算按屏高给：上面有标题/正在播放/进度条，下面有提示条，列表本身至少留 6 行，
  // 所以树最多占 rows-11 行、且最多 16 行；再小就整个退回单行，把高度留给列表（18 行终端里 5 行树太奢侈）。
  const budget = Math.max(2, Math.min(16, rows - 11));
  if (items.length > budget) return null;
  const out = [];
  for (const it of items) {
    const lead = it.prefix ? 1 : 0;      // 根节点（全部）不再多缩一格
    let prefix = it.prefix;
    let pw = U.width(prefix);
    if (lead + pw + 6 > cols) { prefix = '…' + prefix.slice(-2); pw = 3; }
    const label = U.truncate(it.label, Math.max(4, cols - 3 - lead - pw));
    const active = (it.name === null && !state.dirFilter) || (it.name !== null && it.name === state.dirFilter);
    out.push(
      ' '.repeat(lead) + C.fg(238) + prefix + C.reset + dirChip(` ${label} `, active)
    );
  }
  return out;
}

function render() {
  const cols = process.stdout.columns || 80;
  const rows = process.stdout.rows || 24;
  const out = [];
  const C = U.C;

  const s = state.playing;
  const pos = backend ? backend.position : 0;
  const dur = (s && s.meta && s.meta.duration) || (backend && backend.duration) || 0;

  // 第 1 行：曲库概况 + 当前分类 + 临时消息
  const scopeTxt = state.dirFilter ? ` · ${state.dirFilter}` : '';
  const libLine = `${state.songs.length} 首` + scopeTxt + (state.filter ? ` · 搜索 "${state.filter}"` : '');
  const msg = state.message && Date.now() < state.messageAt ? state.message : '';
  // 搜索词、目录名、临时消息都可能很长，这行曾经直接把整屏顶出去（40 列实测 90 宽）。
  // 先给消息设上限，左边再吃剩下的，两边都截断——绝不是 padEnd 补空格就完事。
  const msgMax = Math.max(0, cols - 16);
  const msgTxt = msg && U.width(msg) > msgMax ? U.truncate(msg, msgMax) : msg;
  const leftW = Math.max(8, cols - U.width(msgTxt) - 2);
  const libName = state.lib === 'remote' || !opts.dir ? '远程库' : path.basename(path.resolve(opts.dir));
  const leftTxt = ` ♪ ${libName}  ${libLine}` + (state.scanning ? ' 扫描中…' : '');
  out.push(clipVisible(
    C.fg(240) + U.padEnd(U.truncate(leftTxt, leftW), leftW) + C.reset +
    (msgTxt ? C.fg(214) + msgTxt + C.reset : '') + ' '
  , cols));

  // 分类树只画在列表视图里，而且是左栏顶部（见 renderList）；
  // 歌词视图寸土寸金，分类靠第 1 行的 `· 中V\眠` 提示。
  if (state.eqPanel) {
    renderEqPanel(out, cols, rows);
  } else if (state.viewMode === 'list') {
    renderList(out, cols, rows);
  } else {
    renderNowPlaying(out, cols, rows, s, pos, dur);
  }

  // 底部按键提示（贴底，按键名高亮）
  out.push(renderHelp(cols));

  while (out.length < rows) out.push('');
  // 最后一道保险：任何一行都不许超过终端宽度（宁可裁掉，也不能让终端折行把整屏顶乱）
  drawFrame(out.slice(0, rows).map((l) => clipVisible(l, cols)));
  // 搜索时把**硬件光标**放到输入框里（用户能看见自己在哪打字），退出时马上藏回去
  if (state.inputMode && helpCursorCol > 0) {
    process.stdout.write(`\x1b[${rows};${helpCursorCol}H` + U.showCursor);
    cursorShown = true;
  } else if (cursorShown) {
    process.stdout.write(U.hideCursor);
    cursorShown = false;
  }
  state.dirty = false;
}

// 均衡器面板：占据正文区，一行一个控件（前置 / 10 段 / 低音 / 高音 / 限幅）。
// 终端不高时用 sel 驱动一个小窗口滚动；条形以 0 dB 为中心（│），两侧最多 ±12 dB（● 是当前值）。
function renderEqPanel(out, cols, rows) {
  const C = U.C;
  const on = state.eqOn;
  out.push('');
  out.push('  ' + C.bold + '均衡器' + C.reset + '  ' + (on ? C.bold + C.fg(81) + '开' + C.reset : C.fg(245) + '关' + C.reset)
    + C.fg(239) + '    e / Esc 关闭' + C.reset);
  out.push('');
  // 给标签(8) + dB(7) + 缩进留够，剩下的都给条；太窄时条至少 9 列
  const barW = Math.max(9, Math.min(31, cols - 26));
  const mid = Math.floor(barW / 2);
  const items = EQ_ITEMS;
  const sel = Math.min(Math.max(0, state.eqPanel.sel), items.length - 1);
  const show = Math.max(3, Math.min(items.length, (rows || 24) - 6));
  // 以选中项为中心开窗；渲染只读 state，不在这里回写滚动位置
  const top = Math.max(0, Math.min(sel - Math.floor(show / 2), items.length - show));
  const cur = {
    gains: state.eqGains, preamp: state.eqPreamp, bass: state.eqBass,
    treble: state.eqTreble, limit: state.eqLimit,
  };
  for (let i = top; i < Math.min(items.length, top + show); i++) {
    const it = items[i];
    const active = i === sel;
    const head = active ? C.fg(195) + C.bold + ' ▶ ' + C.reset : C.fg(238) + '   ' + C.reset;
    const body = active ? C.bold + C.fg(195) : C.fg(245);
    const label = U.padEnd(it.label, 8) + ' ';
    if (it.k === 'limit') {
      const v = state.eqLimit ? '开' : '关';
      out.push(clipVisible(head + body + label + C.reset + body + v, cols));
      continue;
    }
    const g = EQ.valueOf(cur, it);
    const pos = Math.max(0, Math.min(barW - 1, mid + Math.round((g / EQ.MAX_GAIN) * mid)));
    let bar = '';
    for (let k = 0; k < barW; k++) bar += (k === pos && g !== 0) ? '●' : k === mid ? '│' : '─';
    const db = (g > 0 ? '+' : '') + g + ' dB';
    out.push(clipVisible(head + body + label + C.reset + body + bar + C.reset + ' ' + U.padStart(db, 7), cols));
  }
}

// 按键提示：整行深灰底做成状态条，按键名亮青加粗、说明浅灰
// 顺序＝截断优先级：窄屏放不下时先丢掉后面几项，所以常用键放前面
// m 那一项的说明就是**当前播放模式**，顺手当状态显示
function helpItems() {
  if (state.eqPanel) {
    return [['空格', state.eqOn ? '关' : '开'], ['↑↓', '选项'], ['←→', '±1dB'], ['e', '关闭']];
  }
  const items = [
    ['空格', '播/停'], ['m', playModeInfo().label], ['↑↓', '选曲'], ['np', '切歌'],
    ['<>', '倍速'], ['←→', '5s'],
    ['q', '退出'], ['l', '列表'],
  ];
  // 只有配了远程库才提示 r：没配的人看到这个键只会困惑
  if (state.remoteSongs.length) items.push(['r', state.lib === 'remote' ? '本地' : '远程']);
  // e 放最后：窄屏优先保住「/ 搜索」，均衡器是低频操作，被截掉不心疼
  items.push(['[]', '分类'], ['+-', '音量'], ['/', '搜索'], ['e', '均衡']);
  return items;
}
let helpCursorCol = 0;   // 搜索输入时光标应该在的列（0 = 不在输入模式）
let cursorShown = false;  // 硬件光标当前是否显示
function renderHelp(cols) {
  const C = U.C;
  const limit = Math.max(1, cols - 1);   // 留 1 列：贴底行写满整行在部分终端会触发换行滚动
  if (state.inputMode) {
    // 输入框：固定宽度（最多 30 列），右边留白——框窄一点，「框里就是输入区」才一眼看得出来
    const head = ' 搜索 ';
    const cnt = state.filter ? `  ${state.view.length} 首` : '';
    let tail = '  Enter 确认 · Esc 取消';
    let boxW = limit - U.width(head) - U.width(cnt) - U.width(tail);
    if (boxW < 6) { tail = ''; boxW = limit - U.width(head) - U.width(cnt); }  // 太窄就先丢说明文字
    boxW = Math.max(1, Math.min(30, boxW));
    // 连输入框都放不下时，退化成一行纯文本：宁可不好看，也不能把提示条顶出屏幕
    if (limit < U.width(head) + boxW + U.width(cnt)) {
      return C.bg(236) + C.fg(117) + C.bold + U.truncate(head + state.filter + cnt, limit) + C.reset;
    }
    const typed = U.truncate(state.filter, Math.max(1, boxW - 1));
    const box = U.padEnd(typed + '▏', boxW);     // ▏ 是兜底光标（硬件光标会盖住它）
    helpCursorCol = U.width(head) + U.width(typed) + 1;   // 1-based 列号
    // 不高亮：标签沿用按键名那套亮青，输入内容用正常前景色，只靠 ▏ 标位置
    const used = U.width(head) + boxW + U.width(cnt) + U.width(tail);
    return C.bg(236) + C.fg(117) + C.bold + head + C.reset + C.bg(236)
      + C.fg(252) + box
      + C.fg(214) + cnt + C.fg(250) + tail
      + ' '.repeat(Math.max(0, limit - used)) + C.reset;
  }
  helpCursorCol = 0;
  let line = '';
  let used = 0;
  // 搜索生效（已按 Enter 确认、不在输入状态）时，把过滤条件摆在提示条最前面：
  // 顶部那行是淡灰小字，一眼看不到；这里只用一个浅暖色标出来，不额外铺背景
  if (state.filter) {
    const tag = ` 搜索「${state.filter}」 ${state.view.length} 首 `;
    const w = U.width(tag);
    if (w <= limit) {
      line += C.fg(215) + tag;
      used += w;
    }
  }
  for (const [key, desc] of helpItems()) {
    const keyTxt = ` ${key} `;
    const descTxt = `${desc} `;
    const w = U.width(keyTxt) + U.width(descTxt);
    if (used + w > limit) break;
    // 按键名亮青加粗，说明浅灰；整行铺深灰底做成状态条，一眼能看出是操作提示
    line += C.fg(117) + C.bold + keyTxt + C.reset + C.bg(236) + C.fg(250) + descTxt;
    used += w;
  }
  return C.bg(236) + line + ' '.repeat(Math.max(0, limit - used)) + C.reset;
}
// 差分重绘：只输出和上一帧不同的行，这样可以做到 20fps 而不闪
let lastFrame = [];
let fullRedraw = false;   // 自检用：整帧输出，方便按行解析
function drawFrame(lines) {
  const C = U.C;
  if (fullRedraw) {
    process.stdout.write(U.home + lines.map((l) => l + C.reset + '\x1b[K').join('\r\n'));
    lastFrame = lines.slice();
    return;
  }
  let buf = '';
  if (lastFrame.length !== lines.length) {
    buf += U.clear + U.home;
    lastFrame = [];
  }
  for (let i = 0; i < lines.length; i++) {
    if (lines[i] !== lastFrame[i]) {
      buf += `\x1b[${i + 1};1H` + lines[i] + C.reset + '\x1b[K';
    }
  }
  if (buf) process.stdout.write(buf);
  lastFrame = lines.slice();
}

function resetFrame() { lastFrame = []; }

// 进度条那一行：列表视图和歌词视图共用，保证两种视图都能看到进度
function progressLine(cols, pos, dur) {
  const C = U.C;
  const st = backend ? backend.state : 'stopped';
  const icon = st === 'playing' ? '▶' : st === 'paused' ? '‖' : '■';
  const pct = dur > 0 ? Math.round((pos / dur) * 100) : 0;
  const timeTxt = `${U.fmtTime(pos)} / ${U.fmtTime(dur)}`;
  const spd = backend && backend.speed ? backend.speed : 1;
  const spdTxt = `${spd > 0 ? spd : 1}x`;   // 始终显示，让用户知道有倍速这个功能
  const volTxt = backend ? `vol ${backend.volume}` : '';
  // 右侧信息按可用宽度分三档：完整 → 去掉音量 → 只留状态和倍速
  const pctTxt = `${icon} ${String(pct).padStart(3)}% ${spdTxt}`;
  const fixed = 1 + 1 + U.width(timeTxt) + 1;   // 前导空格 + 条与时间之间的空格 + 时间 + 空格
  let rightTxt = volTxt ? `${pctTxt}  ${volTxt}` : pctTxt;
  let barW = cols - 1 - fixed - U.width(rightTxt);
  if (barW < 12 && volTxt) { rightTxt = pctTxt; barW = cols - 1 - fixed - U.width(rightTxt); }
  if (barW < 10) { rightTxt = `${icon} ${spdTxt}`; barW = cols - 1 - fixed - U.width(rightTxt); }
  barW = Math.max(4, barW);
  // 固定字串（时间/倍速/音量）在 20 列这种极限宽度下仍然放不下，最后按可见列硬裁一次
  return clipVisible(' ' + progressBar(pos, dur, barW) +
    ' ' + C.fg(252) + timeTxt + C.reset +
    ' ' + C.fg(st === 'paused' ? 214 : 114) + rightTxt + C.reset, cols);
}

function renderNowPlaying(out, cols, rows, s, pos, dur) {
  const C = U.C;
  if (!s) {
    out.push('');
    // 同样分场景：库是空的 / 被搜索或分类筛掉了 / 只是还没开始播
    let why = '库里没有音频文件，或目录为空';
    if (state.view.length > 0) why = '未在播放（Enter 或空格开始）';
    else if (state.songs.length > 0) {
      why = state.filter ? '没有匹配的歌（按 Esc 清掉搜索）' : `「${state.dirFilter || '全部'}」下没有歌`;
    }
    out.push(C.fg(245) + U.center(why, cols) + C.reset);
    // 补到提示条上面一行（不是固定第 4 行起）：否则最后一行永远空着
    while (out.length < rows - 1) out.push('');
    return;
  }
  out.push('');
  out.push(' ' + C.bold + C.fg(81) + U.truncate(songLabel(s), cols - 2) + C.reset);

  const artist = songArtist(s);
  const album = (s.meta && s.meta.album) || '';
  // 目录标签要按「纯文本」宽度算预算：U.width 会把颜色转义也数进去，
  // 否则带颜色的 [relDir] 会白吃掉十几列，副标题被提前截短。
  const relTxt = s.relDir ? U.truncate(s.relDir, Math.max(1, cols - 10)) : '';
  const dirTag = relTxt ? C.fg(238) + `[${relTxt}]` + C.reset + ' ' : '';
  const dirTagW = relTxt ? U.width(relTxt) + 3 : 0;
  const line2 = [artist, album].filter(Boolean).join(' · ');
  out.push(' ' + dirTag + C.fg(250) + U.truncate(line2 || s.name, Math.max(1, cols - 2 - dirTagW)) + C.reset);
  // 三态：有数据 / 还没探到 / 探过但失败（后者不能一直写「读取中…」骗人）
  const infoTxt = fmtInfo(s) || (s && s.url ? '远程库 · 无本地元数据' : (s && s.metaFail >= 3) ? '读不出元信息' : '读取中…');
  out.push(' ' + C.fg(244) + U.truncate(infoTxt, cols - 2) + C.reset);

  out.push(progressLine(cols, pos, dur));
  out.push(' ' + C.fg(237) + '─'.repeat(Math.max(0, cols - 2)) + C.reset);

  // 歌词区
  const top = out.length;
  const bottom = rows - 1;   // 提示行贴最后一行，下面不再留空
  const avail = Math.max(0, bottom - top);
  // 歌词区高度：默认占可用高度的 70%（最少 3 行、最多 14 行），可用 --lyrics-lines 固定
  const area = opts.lyricsLines > 0
    ? Math.min(avail, opts.lyricsLines)
    : Math.min(avail, Math.max(3, Math.min(14, Math.round(avail * 0.7))));
  // 剩余空间上下均分，让歌词块整体居中
  const margin = Math.max(0, Math.floor((avail - area) / 2));
  for (let i = 0; i < margin; i++) out.push('');
  if (!state.lrc) {
    // 空间不够时一条都不补：宁可这屏空着，也不能把底部提示条顶出屏幕
    if (out.length + 1 < bottom) {
      const why = state.lyricsReady === false ? '歌词加载中…'
        : s && s.url ? '远程库没有歌词'
          : state.lyricsIndex.length === 0 ? '没有找到歌词文件' : '这首歌没有匹配到歌词';
      out.push('');
      out.push(C.fg(242) + U.center(why, cols) + C.reset);
      if (state.lyricsReady !== false && state.lyricsIndex.length && out.length < bottom) {
        out.push(C.fg(238) + U.center(`已索引 ${state.lyricsIndex.length} 个歌词文件`, cols) + C.reset);
      }
    }
    while (out.length < bottom) out.push('');
    return;
  }

  const idx = currentLrcIndex(pos);
  const lines = state.lrc.lines;
  const padTop = lines.length < area ? Math.floor((area - lines.length) / 2) : 0;
  for (let i = 0; i < padTop; i++) out.push('');
  const visArea = Math.max(0, area - padTop);
  const half = Math.floor(visArea / 2);
  const start = Math.max(0, Math.min(idx - half, lines.length - visArea));
  for (let i = 0; i < visArea; i++) {
    const li = start + i;
    const l = lines[li];
    if (!l) { out.push(''); continue; }
    const txt = U.center(U.truncate(l.text, cols - 4), cols - 2);
    if (li === idx) out.push(' ' + C.bold + C.fg(195) + txt + C.reset);
    else out.push(' ' + C.fg(241) + txt + C.reset);
  }
  // 补齐到 bottom，保证提示行永远贴在最后一行
  while (out.length < bottom) out.push('');
}

function renderList(out, cols, rows) {
  const C = U.C;
  const listBottom = rows - 1;
  const s = state.playing;
  const pos = backend ? backend.position : 0;
  const dur = (s && s.meta && s.meta.duration) || (backend && backend.duration) || 0;

  // 当前播放 + 进度条：列表展开也不遮挡（和歌词视图一样始终能看到）
  if (s) {
    const relTxt = s.relDir ? U.truncate(s.relDir, Math.max(1, Math.floor(cols * 0.5))) : '';
    const dirTagW = relTxt ? U.width(relTxt) + 3 : 0;   // 纯文本宽度，别把颜色转义算进去
    // 歌手名可能很长（"双笙 (陈元汐)&樊棋&易言&南久" 有 24 列），不截断会把整行顶出窄屏。
    // 给它最多 45% 的剩余宽度，剩下的留给歌名。
    const room = Math.max(4, cols - 2 - dirTagW);
    const artistMax = Math.max(0, Math.floor(room * 0.45));
    const artist = songArtist(s);
    const artistTxt = artist && artistMax > 3 ? U.truncate(artist, artistMax) : '';
    const tail = artistTxt ? ` · ${artistTxt}` : '';
    const budget = Math.max(1, cols - 2 - dirTagW - U.width(tail));
    out.push(
      ' ' + (relTxt ? C.fg(238) + `[${relTxt}]` + C.reset + ' ' : '') +
      C.bold + C.fg(81) + U.truncate(songLabel(s), budget) + C.reset +
      C.fg(250) + tail + C.reset
    );
    out.push(progressLine(cols, pos, dur));
  } else {
    // 空列表要说清为什么空：整个目录没歌，还是被分类/搜索筛掉了——否则只是一片空白
    let empty = '未在播放（↑↓ 选曲，Enter 或空格开始）';
    if (state.view.length === 0) {
      empty = state.songs.length === 0
        ? '这个目录里没有音频文件'
        : (state.filter ? '没有匹配的歌（按 Esc 清掉搜索）' : `「${state.dirFilter || '全部'}」下没有歌`);
    }
    out.push(' ' + C.fg(240) + U.truncate(empty, cols - 2) + C.reset);
  }

  // ---- 版式：分类树 | 歌曲 | 歌词 ----
  // 以前是「树压在列表上面」，同一列占两层；现在三块并排：树在最左选分类，中间选歌，右边看歌词。
  // 宽度不够就先丢歌词（两列：树 | 歌曲），再不够就退回单列（树在上、列表在下）。
  const treeW = Math.min(26, Math.max(16, Math.round(cols * 0.18)));
  const midW = Math.min(50, Math.max(30, Math.round(cols * 0.34)));
  const lyricW = cols - treeW - midW - 6;           // 两条 ' │ ' 各 3 列
  const threeCol = cols >= 76 && lyricW >= 24;

  const treeW2 = Math.min(30, Math.max(18, Math.round(cols * 0.3)));
  const twoCol = !threeCol && cols >= 56;
  let stacked = !threeCol && !twoCol;

  // 分类多到树会被正文挤没时，整棵树退回「占满整宽的单行导航条」——只缩在左栏里会被截成
  // 「全部 188 …」，一个分类都点不到；单行条至少把整行宽度用满，左栏随之让给列表。
  const treeItems = dirTreeItems();
  let treeLines = renderDirTree(treeItems, threeCol ? treeW : twoCol ? treeW2 : cols - 2, rows);
  if (!treeLines) {
    out.push(renderDirBar(cols));
    treeLines = [];
    stacked = true;
  }
  const songColW = stacked ? cols - 2 : threeCol ? midW : cols - treeW2 - 3;
  const height = Math.max(1, listBottom - (out.length + (stacked ? treeLines.length : 0) + 1));

  // ---- 中栏：列表（按文件夹分组）----
  // 树只负责选分类，歌一多还是「中V」「日V」混在一片，所以列表也按 relDir 分组：
  // 组头一行文件夹名，歌缩进挂在下面，组头之间照旧用 ├─/└─ 连。
  // 只有一组时不画组头（比如已经选中「眠」），否则白吃一行。
  const HEAD = 8;                       // ' ' mark ' ' 序号(3) '  '
  const DUR_W = 7;                      // '03:18' / '--:--' / '1:02:33'
  const durStart = songColW - 1 - DUR_W;   // 时长起点（固定，右边留 1 列避免贴边）

  const byDir = new Map();
  state.view.forEach((it, i) => {
    const k = it.relDir || '';
    if (!byDir.has(k)) byDir.set(k, []);
    byDir.get(k).push(i);
  });
  const order = [];
  // rebuildDirs 里根目录叫「(根目录)」，这里的桶键是空串，得对一下名字
  for (const d of state.dirs) { const k = d.name === '(根目录)' ? '' : d.name; if (byDir.has(k)) order.push(k); }
  for (const k of byDir.keys()) if (!order.includes(k)) order.push(k);

  // 组名相对当前分类：选中「中V」时，它自己的歌显示成「(本目录)」，子文件夹只写「眠」
  const relKey = (k) => {
    const f = state.dirFilter;
    if (!f) return k;
    if (k === f) return '';
    return k.indexOf(f + path.sep) === 0 ? k.slice(f.length + 1) : k;
  };
  const parentRel = (rel) => {
    const i = rel.lastIndexOf(path.sep);
    return i < 0 ? null : rel.slice(0, i);
  };
  const groups = order.map((k) => ({ k, idxs: byDir.get(k), rel: relKey(k) }));
  const lastRel = new Map();
  for (const g of groups) lastRel.set(parentRel(g.rel), g.rel);
  // DFS 序保证父组先出现，祖先前缀照着「谁是不是同级最后一个」推
  const groupPrefix = (rel) => {
    const segs = rel ? rel.split(path.sep) : [];
    let prefix = '';
    for (let i = 1; i < segs.length; i++) {
      const anc = segs.slice(0, i).join(path.sep);
      prefix += lastRel.get(parentRel(anc)) === anc ? '   ' : '│  ';
    }
    return prefix + (lastRel.get(parentRel(rel)) === rel ? '└─' : '├─');
  };

  const SONG_INDENT = groups.length > 1 ? 2 : 0;   // 歌比组头多缩两格，层级一眼可见；只有一组就别缩了
  const nameArea = Math.max(6, durStart - HEAD - 1 - SONG_INDENT);

  const disp = [];                     // 展示行：组头 + 歌
  const songRow = [];                  // 歌下标 → 展示行号（滚动要按它对齐）
  let songNo = 0;                      // 歌在整张列表里的序号：按展示顺序 1..N，滚动/重排都不变
  for (const g of groups) {
    if (groups.length > 1) {
      const segs = g.rel ? g.rel.split(path.sep) : [];
      const label = segs.length ? segs[segs.length - 1] : (state.dirFilter ? '(本目录)' : '(根目录)');
      const gp = groupPrefix(g.rel);
      // 组头必须在中栏宽度内截断：只拼不截会让整行顶穿右栏（100 列时曾到 136 列）
      const labelW = Math.max(1, songColW - 3 - U.width(gp));
      disp.push({ kind: 'group', text: ' ' + C.fg(238) + gp + C.reset + ' ' + C.fg(245) + U.truncate(label, labelW) + C.reset });
    }
    const depth = g.rel ? g.rel.split(path.sep).length - 1 : 0;
    for (const i of g.idxs) { songRow[i] = disp.length; disp.push({ kind: 'song', idx: i, depth, no: ++songNo }); }
  }

  // 滚动：按「选中那首在展示行里的位置」定窗口，组头也跟着滚，不会把选中的歌挡住
  const selRow = songRow[state.sel] != null ? songRow[state.sel] : 0;
  let top = Math.max(0, selRow - Math.floor(height / 2));
  if (top + height > disp.length) top = Math.max(0, disp.length - height);

  // ---- 中栏：列表行 ----
  // 每行只有「标记 序号 名称」；正在播放那行额外带「歌手」。
  // 时长钉在最右 DUR_W 列右对齐 —— 起点只取决于 songColW，不随名称/歌手长度浮动，所以时间永远在同一条竖线上。
  const listRows = [];
  for (let i = 0; i < height; i++) {
    const d = disp[top + i];
    if (!d) { listRows.push(''); continue; }
    if (d.kind === 'group') { listRows.push(d.text); continue; }
    const si = d.idx;
    const it = state.view[si];
    const isCur = state.playing && state.playing.path === it.path;
    const isSel = si === state.sel;
    const mark = isCur ? '▶' : ' ';
    // 远程歌不探元数据（每首都要走网络），用文件大小占位；本地照旧显示时长
    const durTxt = it.meta && it.meta.duration ? U.truncate(U.fmtTime(it.meta.duration), DUR_W)
      : (it.url && it.size ? U.truncate(U.fmtSize(it.size), DUR_W) : '--:--');

    // 歌手只给正在播放那首，最多 12 列；再窄就把歌手让掉，名称优先
    const depth = d.depth || 0;
    const ind = SONG_INDENT + 2 * depth;                     // 歌比组头再缩两格/层
    const area = Math.max(1, nameArea - 2 * depth);          // 缩进吃掉多少，可用宽度就少多少
    const artistRaw = songArtist(it);
    let artistW = isCur ? Math.min(12, U.width(artistRaw)) : 0;
    artistW = Math.min(artistW, Math.max(0, area - 4));
    // 行宽恒等式：ind + 16 + nameW + artist ≤ songColW（16 = 缩进后的标记/序号/间隔/时长）
    const nameW = Math.max(1, Math.min(area, songColW - ind - 16 - (artistW > 0 ? artistW + 1 : 0)));

    let mid = U.padEnd(U.truncate(songLabel(it), nameW), nameW);
    if (artistW > 0) mid += ' ' + U.padEnd(U.truncate(artistRaw, artistW), artistW);
    let row = ' '.repeat(ind) + ` ${mark} ${String(d.no).padStart(3)}  ${mid} ${U.padStart(durTxt, DUR_W)}`;
    if (isSel) row = C.rev + U.padEnd(row, songColW) + C.reset;
    else if (isCur) row = C.fg(114) + row + C.reset;
    listRows.push(row);
  }

  const scope = state.dirFilter ? state.dirFilter : rootName();
  const headTxt = ` ${scope} · ${state.view.length} 首${state.filter ? `（搜索：${state.filter}）` : ''}`;

  // 单列：树在上、表头、列表在下
  if (stacked) {
    for (const t of treeLines) out.push(t);
    // 同样要截断：搜索词长一点这行就整条溢出
    out.push(C.fg(244) + U.truncate(headTxt, cols) + C.reset);
    for (const r of listRows) out.push(r);
    while (out.length < listBottom) out.push('');
    return;
  }

  out.push(C.fg(244) + U.truncate(headTxt, cols) + C.reset);
  const sep = C.fg(237) + ' │ ' + C.reset;
  const ps = s;

  // 两列：树 | 歌曲（终端不够宽放歌词时，歌词去 `l` 视图看）
  if (twoCol) {
    for (let i = 0; i < height; i++) {
      const t = treeLines[i] ? padVisible(treeLines[i], treeW2) : ' '.repeat(treeW2);
      const songCell = listRows[i] ? padVisible(listRows[i], songColW) : ' '.repeat(songColW);
      out.push(t + sep + songCell);
    }
    while (out.length < listBottom) out.push('');
    return;
  }

  // 三列：右栏歌词以当前行为中心滚动，跟中间那列同高
  const lyricRows = [];
  if (ps && state.lrc && state.lrc.lines.length) {
    const lines = state.lrc.lines;
    const idx = currentLrcIndex(pos);
    const half = Math.floor(height / 2);
    const ls = Math.max(0, Math.min(idx - half, lines.length - height));
    for (let i = 0; i < height; i++) {
      const l = lines[ls + i];
      if (!l) { lyricRows.push(''); continue; }
      const t = U.center(U.truncate(l.text, Math.max(4, lyricW - 2)), lyricW);
      if (ls + i === idx) lyricRows.push(C.bold + C.fg(195) + t + C.reset);
      else lyricRows.push(C.fg(241) + t + C.reset);
    }
  } else {
    const remoteSong = !!(ps && ps.url);
    const txt = state.lyricsReady === false ? '歌词加载中…'
      : remoteSong ? '远程库没有歌词'
        : ps ? '这首歌没有歌词' : '没有在播放';
    lyricRows.push(C.fg(240) + U.center(txt, lyricW) + C.reset);
  }

  for (let i = 0; i < height; i++) {
    const t = treeLines[i] ? padVisible(treeLines[i], treeW) : ' '.repeat(treeW);
    const songCell = listRows[i] ? padVisible(listRows[i], songColW) : ' '.repeat(songColW);
    out.push(t + sep + songCell + sep + (lyricRows[i] || ' '.repeat(lyricW)));
  }
  while (out.length < listBottom) out.push('');
}

function setFullRedraw(v) { fullRedraw = !!v; }

module.exports = {
  setLive, setFullRedraw,
  currentLrcIndex,
  render, renderHelp, helpItems, drawFrame, resetFrame,
  progressBar, progressLine,
};
