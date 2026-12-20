'use strict';
// 零依赖单元测试：按键映射、参数解析、歌词时序、渲染宽度
// 运行：node test/run-tests.js
const path = require('path');
const fs = require('fs');
const os = require('os');

const P = require('../player.js');
const U = require('../lib/ui');
const lyrics = require('../lib/lyrics');

P.setPersist(false);   // 测试绝不碰用户的 config.json
let pass = 0;
let fail = 0;
const failures = [];

function ok(cond, name, extra = '') {
  if (cond) { pass++; console.log(`  ✓ ${name}`); }
  else { fail++; failures.push(name + (extra ? ` — ${extra}` : '')); console.log(`  ✗ ${name}${extra ? ' — ' + extra : ''}`); }
}

function eq(a, b, name) { ok(a === b, name, `期望 ${JSON.stringify(b)}，实际 ${JSON.stringify(a)}`); }

// ---------- 桩后端 ----------
function makeStub() {
  return {
    volume: 80, state: 'playing', file: 'C:\\x.mp3', duration: 30, position: 10,
    eq: { on: false, gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], preamp: 0, bass: 0, treble: 0, limit: false }, volumeMax: 200,
    calls: [],
    setEq(eqState) { this.eq = eqState; this.calls.push('eq:' + (eqState.on ? 'on' : 'off') + ':' + (eqState.gains || []).join(',')); },
    toggle() { this.calls.push('toggle'); this.state = this.state === 'playing' ? 'paused' : 'playing'; },
    seek(t) { this.calls.push('seek:' + Number(t).toFixed(1)); this.position = t; },
    setVolume(v) { this.volume = v; this.calls.push('vol:' + v); },
    load(f, d, s) { this.calls.push('load'); this.file = f; this.duration = d; this.position = s || 0; },
    stop() { this.calls.push('stop'); },
    pause() { this.calls.push('pause'); },
    resume() { this.calls.push('resume'); },
    dispose() { this.calls.push('dispose'); },
  };
}

const tmp = path.join(os.tmpdir(), 'tp-test-' + process.pid);
fs.rmSync(tmp, { recursive: true, force: true });
fs.mkdirSync(path.join(tmp, 'music'), { recursive: true });
fs.mkdirSync(path.join(tmp, 'lrc'), { recursive: true });
// 造两个假音频文件（只验证扫描，不解码）
fs.writeFileSync(path.join(tmp, 'music', '01. A歌.mp3'), Buffer.alloc(1024));
fs.writeFileSync(path.join(tmp, 'music', 'B歌.flac'), Buffer.alloc(1024));
fs.writeFileSync(path.join(tmp, 'lrc', 'A歌.lrc'), '[00:01.00]第一行\n[00:05.50]第二行\n[00:09.00]第三行\n');

console.log('== 参数解析 ==');
{
  const o = P.parseArgs(['D:\\Music', '--lyrics', 'D:\\lrc1', '-l', 'D:\\lrc2', '--volume', '55', '--no-recursive', '--start', '12.5']);
  eq(o.dir, 'D:\\Music', '目录');
  eq(o.lyricsDirs.length, 2, '两个歌词目录');
  eq(o.volume, 55, '音量');
  eq(o.recursive, false, '非递归');
  eq(o.start, 12.5, '起始位置');
  eq(P.parseArgs(['--mode', 'shuffle']).playMode, 'shuffle', '--mode 参数');
  eq(P.parseArgs(['-m', 'One']).playMode, 'one', '-m 大小写归一');
}

console.log('\n== 按键序列解析 ==');
{
  eq(P.splitKeys('\x1b[C').join('|'), '\x1b[C', '右箭头');
  eq(P.splitKeys('ab').join('|'), 'a|b', '两个普通键');
  eq(P.splitKeys('\x1b[5~').join('|'), '\x1b[5~', 'PgUp');
  eq(P.splitKeys(' \x1b[D').length, 2, '空格+左箭头 = 2 个键');
  eq(P.splitKeys('\x1b[1;5C').length, 0, '不认识的 CSI 序列整个吞掉，不发 Esc');
  eq(P.splitKeys('\x1bq').join('|'), '\x1b|q', 'Esc 后面的普通字符不被吞');
}

console.log('\n== 路径规范化 ==');
{
  const { pathKey } = require('../lib/paths');
  eq(path.isAbsolute(pathKey('a/b/../c')), true, '转成绝对路径并折叠 ..');
  eq(pathKey('a/b/../c').endsWith(path.join('a', 'c')), true, '折叠 .. 后落在 a/c');
  if (process.platform === 'win32') {
    eq(pathKey('D:\\Music\\A.mp3'), pathKey('d:\\music\\a.mp3'), 'Windows 路径大小写不敏感');
  }
}

console.log('\n== 库扫描 ==');
P.setOpts({ dir: path.join(tmp, 'music'), recursive: true, lyricsDirs: [], volume: 80, start: 0 });
P.setLyricDirs([path.join(tmp, 'lrc')]);
P.setBackend(makeStub());
P.state.playing = null;
P.state.filter = '';
P.rescan(false);
eq(P.state.songs.length, 2, '扫描到 2 首');
eq(P.state.view.length, 2, '视图 2 首');

console.log('\n== 按键行为 ==');
{
  const b = P.getBackend();
  b.calls.length = 0;
  P.handleKey(' ');
  ok(b.calls.includes('toggle'), '空格 → toggle 播放/暂停');

  b.position = 10;
  b.calls.length = 0;
  P.handleKey('\x1b[C');
  ok(b.calls.some((c) => c === 'seek:15.0'), '右箭头 → seek +5s', b.calls.join(','));

  b.calls.length = 0;
  P.handleKey('\x1b[D');
  ok(b.calls.some((c) => c === 'seek:10.0'), '左箭头 → seek -5s', b.calls.join(','));

  b.calls.length = 0;
  P.handleKey('+');
  eq(b.volume, 85, '加号 → 音量 +5');
  P.handleKey('-');
  eq(b.volume, 80, '减号 → 音量 -5');

  P.state.sel = 0;
  P.handleKey('j');
  eq(P.state.sel, 1, 'j → 选中下移');
  P.handleKey('k');
  eq(P.state.sel, 0, 'k → 选中上移');
  P.handleKey('G');
  eq(P.state.sel, 1, 'G → 末尾');
  P.handleKey('g');
  eq(P.state.sel, 0, 'g → 开头');

  const modeBefore = P.state.viewMode;
  P.handleKey('l');
  ok(P.state.viewMode !== modeBefore, 'l → 切换视图');
  P.handleKey('l');

  // 边界：选中不能越界
  P.state.sel = 0;
  P.handleKey('k');
  eq(P.state.sel, 0, '首项再上移不越界');
}

console.log('\n== 搜索过滤 ==');
{
  P.handleKey('/');
  ok(P.state.inputMode === true, '/ → 进入输入模式');
  P.handleKey('B');
  eq(P.state.filter, 'B', '输入字符进入过滤条件（保留原样，比较时转小写）');
  eq(P.state.view.length, 1, '过滤后 1 首');
  P.handleKey('\x7f');
  eq(P.state.filter, '', '退格删除');
  eq(P.state.view.length, 2, '退格后恢复 2 首');
  P.handleKey('\r');
  ok(P.state.inputMode === false, 'Enter → 退出输入模式');
}

console.log('\n== 歌词时序 ==');
{
  const lrc = fs.readFileSync(path.join(tmp, 'lrc', 'A歌.lrc'), 'utf8');
  const parsed = lyrics.parseLrc(lrc);
  eq(parsed.lines.length, 3, '解析 3 行歌词');
  ok(Math.abs(parsed.lines[1].t - 5.5) < 1e-6, '第二行时间 5.5s');
  P.state.lrc = { lines: parsed.lines, meta: parsed.meta };
  eq(P.currentLrcIndex(0.5), -1, '0.5s 还没到第一行');
  eq(P.currentLrcIndex(1.0), 0, '1s 命中第一行');
  eq(P.currentLrcIndex(6.0), 1, '6s 命中第二行');
  eq(P.currentLrcIndex(100), 2, '超出后停在最后一行');
}

console.log('\n== 歌词头部噪音 ==');
{
  // 很多 .lrc 头几行把歌名和制作名单也打了时间轴，播放时会当歌词滚出来
  const dirty = [
    '[ti:测试歌]', '[ar:歌手甲]',
    '[00:00.10]测试歌 - 歌手甲',
    '[00:01.00]词：某人', '[00:01.50]曲：某人',
    '[00:02.00]吉他：某人', '[00:02.50]民乐：某人',
    '[00:02.80]以下歌词翻译由某模型提供',
    '[00:03.00]南：',
    '[00:04.00]第一句歌词',
  ].join('\n');
  const d = lyrics.parseLrc(dirty, '测试歌 - 歌手甲');
  eq(d.lines.length, 1, '头部歌名/制作名单/说明/演唱前缀都剥掉，只剩正文');
  eq(d.lines[0].text, '第一句歌词', '留下的是真正的第一句');

  // 副歌里重复出现的歌名不能被误伤：只在头部连续那几行里剥
  const keep = ['[ti:重复]', '[00:00.00]重复', '[00:10.00]正文一句', '[00:20.00]重复'].join('\n');
  const k = lyrics.parseLrc(keep, '重复');
  eq(k.lines.length, 2, '开头的歌名剥掉，后面的同名歌词保留');
  eq(k.lines[1].text, '重复', '副歌里的歌名还在');

  // 没有 [ti:] 时用文件名兜底
  const noTag = ['[00:00.00]歌名乙 - 歌手乙', '[00:05.00]歌词来了'].join('\n');
  const n = lyrics.parseLrc(noTag, '歌名乙 - 歌手乙-专辑名');
  eq(n.lines.length, 1, '无标签时按文件名剥歌名行');
  eq(n.lines[0].text, '歌词来了', '无标签时正文保留');

  // 带演唱者前缀的真歌词不能被当成前缀行剥掉
  const sung = ['[00:00.00]乐：启程时迎着日出'].join('\n');
  eq(lyrics.parseLrc(sung, 'x').lines.length, 1, '「乐：启程时迎着日出」是正文不是噪音');

  // 以「注 / 说明」开头的第一句真歌词：没有冒号，不能被当说明行剥掉
  const noteLike = ['[00:00.00]注定要分开', '[00:05.00]第二句'].join('\n');
  eq(lyrics.parseLrc(noteLike, 'x').lines.length, 2, '「注定要分开」不被当成「注：…」');
  const noteLike2 = ['[00:00.00]说明不了什么', '[00:05.00]第二句'].join('\n');
  eq(lyrics.parseLrc(noteLike2, 'x').lines[0].text, '说明不了什么', '「说明不了什么」保留');
  // 带冒号的说明行仍然剥掉
  const noteReal = ['[00:00.00]注：本站歌词由网友上传', '[00:05.00]第一句'].join('\n');
  eq(lyrics.parseLrc(noteReal, 'x').lines[0].text, '第一句', '带冒号的「注：」仍然剥掉');
}

console.log('\n== 歌词匹配 ==');
{
  const idx = lyrics.buildIndex([path.join(tmp, 'lrc')]);
  eq(idx.length, 1, '索引 1 个歌词文件');
  const songA = { base: '01. A歌', name: '01. A歌.mp3', path: 'x', meta: null };
  const hitA = lyrics.match(songA, idx);
  ok(hitA && hitA.score <= 100, '带编号的歌名能归一化命中');
  const songC = { base: '完全无关的歌', name: '完全无关的歌.mp3', path: 'y', meta: null };
  ok(lyrics.match(songC, idx) === null, '无关歌曲不误配');
}

console.log('\n== 刷新后光标位置 ==');
{
  // 曲库/歌词刷新会重建视图：光标必须跟着「那首歌」走，不能跳回正在播放的位置
  const saved = P.state.playing;
  P.rescan(false);
  P.state.playing = P.state.view[0];
  P.state.sel = P.state.view.length - 1;    // 翻到最后一首（离播放位置最远）
  const target = P.state.view[P.state.sel].path;
  // 伪造一次文件变化，逼 rescan 真走重建路径——否则会被「没变就跳过」提前返回，这条就成了空过
  P.state.songs[0].size = -1;
  P.rescan(true);                           // 模拟一次刷新
  eq(P.state.view[P.state.sel].path, target, '刷新后光标留在原来那首（不跳回播放位置）');
  eq(P.state.playing.path, P.state.view[0].path, '刷新不影响正在播放的那首');
  P.state.playing = saved;
}

// 「没变就跳过」：改一个 .lrc 会连带触发 rescan，不该把整个库重建一遍
{
  P.rescan(false);
  const ref = P.state.songs;
  P.state.songs[0].meta = { title: '已经探测过' };
  eq(P.rescan(true), false, '曲库没变 → rescan 返回 false');
  ok(P.state.songs === ref, '曲库没变 → songs 数组没被重建');
  eq((P.state.songs[0].meta || {}).title, '已经探测过', '曲库没变 → 已探测的元数据还在');
}

// 真的变了才值得重建
{
  P.rescan(false);
  const before = P.state.songs;
  P.state.songs[0].size = -1;
  eq(P.rescan(true), true, '文件有变化 → rescan 返回 true');
  ok(P.state.songs !== before, '文件有变化 → songs 被重建');
}

// 但「数组重建」不等于「对象全换」：没改动的歌按 path 复用，已探测的 meta 不能丢
{
  P.rescan(false);
  const before = P.state.songs.slice();
  const kept = before[0];
  kept.meta = { title: '复用测试', duration: 123 };
  const extra = path.join(tmp, 'music', 'C歌.ogg');
  fs.writeFileSync(extra, Buffer.alloc(1024));
  eq(P.rescan(true), true, '新增一首 → rescan 返回 true');
  eq(P.state.songs.length, before.length + 1, '新增的那首也进了库');
  const again = P.state.songs.find((s) => s.path === kept.path);
  ok(again === kept, '没改动的歌 → 复用同一个 song 对象');
  eq((again.meta || {}).title, '复用测试', '没改动的歌 → 已探测的元数据没丢');
  fs.unlinkSync(extra);
  P.rescan(true);
}

// 播放中的歌属于「另一个库」时，rescan 不能把它当成已删掉而停播（本地播着歌 → 切到远程库 → 本地文件变了）
{
  P.rescan(false);
  const remoteSong = { path: 'remote:/x.mp3', url: 'http://h/media?path=x&t=t', base: 'x', ext: '.mp3', relDir: '', size: 1, mtime: 0 };
  const savedPlaying = P.state.playing;
  const savedRemote = P.state.remoteSongs;
  const savedLib = P.state.lib;
  P.state.remoteSongs = [remoteSong];
  P.state.lib = 'local';
  P.state.playing = remoteSong;
  P.state.songs[0].size = -1;               // 强制本地库真走重建
  P.rescan(true);
  eq(P.state.playing, remoteSong, '本地 rescan 不会把正在播的远程歌当成已移除');
  P.state.playing = savedPlaying;
  P.state.remoteSongs = savedRemote;
  P.state.lib = savedLib;
  P.rescan(true);
}

console.log('\n== 分类切换 ==');
{
  P.state.dirFilter = null;
  P.applyFilter();
  const total = P.state.view.length;
  ok(P.state.dirs.length >= 1, '识别出分类', '共 ' + P.state.dirs.length + ' 个');
  P.cycleDir(1);
  ok(P.state.dirFilter !== null, 'cycleDir 切到具体分类', String(P.state.dirFilter));
  ok(P.state.view.every((s) => P.inDir(s, P.state.dirFilter)), '视图只剩该分类的曲目（含子文件夹）');
  P.cycleDir(-1);
  ok(P.state.dirFilter === null, 'cycleDir 转回全部');
  eq(P.state.view.length, total, '回到全部后曲目数一致');
}

console.log('\n== 多级分类（大文件夹里的小文件夹）==');
{
  const root2 = path.join(tmp, 'music2');
  fs.mkdirSync(path.join(root2, '大分类', '小分类'), { recursive: true });
  fs.writeFileSync(path.join(root2, '大分类', '甲.mp3'), Buffer.alloc(64));
  fs.writeFileSync(path.join(root2, '大分类', '小分类', '乙.mp3'), Buffer.alloc(64));
  const songs = require('../lib/library').scan(root2);
  eq(songs.length, 2, '深层文件也被扫到');
  const nested = songs.find((s) => s.base === '乙');
  eq(nested.relDir, path.join('大分类', '小分类'), '小文件夹里的歌带上完整分类路径');

  const savedSongs = P.state.songs;
  const savedFilter = P.state.dirFilter;
  P.state.songs = songs;
  P.state.dirFilter = null;
  P.rebuildDirs();
  const names = P.state.dirs.map((d) => d.name);
  ok(names.includes(path.join('大分类', '小分类')), '导航条里出现小文件夹', names.join(','));
  ok(names.indexOf('大分类') < names.indexOf(path.join('大分类', '小分类')), '父分类排在子分类前面');
  ok(P.state.dirs.find((d) => d.name === '大分类').count === 1, '父分类只数直属的歌（2 首里 1 首在小文件夹）');

  P.state.dirFilter = '大分类';
  P.applyFilter();
  eq(P.state.view.length, 1, '选父分类 → 只出直属那首，不吞子文件夹');
  P.state.dirFilter = path.join('大分类', '小分类');
  P.applyFilter();
  eq(P.state.view.length, 1, '选小分类 → 只剩它自己的歌');
  P.state.dirFilter = null;
  P.applyFilter();
  eq(P.state.view.length, 2, '全部 → 两首都在');

  // 大文件夹里的歌全挪进小文件夹：父分类 0 首，但仍要留在树里（否则直接消失）
  P.state.songs = songs.map((s) => ({ ...s, relDir: path.join('大分类', '小分类') }));
  P.state.dirFilter = null;
  P.rebuildDirs();
  const parent = P.state.dirs.find((d) => d.name === '大分类');
  ok(!!parent, '歌全挪走后父文件夹仍然出现在导航里', P.state.dirs.map((d) => d.name).join(','));
  eq(parent ? parent.count : -1, 0, '父文件夹计数 0');
  P.state.dirFilter = '大分类';
  P.applyFilter();
  eq(P.state.view.length, 0, '选空的大文件夹 → 0 首，不会把子文件夹的歌混进来');

  // 屏幕上按文件夹分组画，键盘上下也得按同一顺序走；文件名的扫描顺序不能决定选曲顺序
  P.state.songs = [
    { relDir: path.join('大分类', '小分类') },
    { relDir: '大分类' },
    { relDir: path.join('大分类', '小分类') },
  ];
  P.state.dirFilter = null;
  P.rebuildDirs();
  P.applyFilter();
  const seq = P.state.view.map((s) => s.relDir);
  ok(seq[0] === '大分类' && seq.slice(1).every((k) => k === path.join('大分类', '小分类')),
    '选曲顺序跟分组顺序一致（父文件夹的直属歌在前）', seq.join(','));

  P.state.songs = savedSongs;
  P.state.dirFilter = savedFilter;
  P.rebuildDirs();
  P.applyFilter();
}

console.log('\n== 播放模式 ==');
{
  eq(P.PLAY_MODES.map((m) => m.id).join('>'), 'all>one>shuffle', '三种模式：循环/单曲/随机');
  eq(P.PLAY_MODES.some((m) => m.id === 'seq'), false, '「顺序」已移除（旧 config 里的 seq 会被忽略 → 回落到循环）');
  eq(P.nextPlayModeId('all', 1), 'one', 'm：循环 → 单曲');
  eq(P.nextPlayModeId('shuffle', 1), 'all', 'm：随机 绕回 循环');
  eq(P.nextPlayModeId('all', -1), 'shuffle', 'M：循环 反向到 随机');
  eq(P.nextPlayModeId('one', -1), 'all', 'M：单曲 反向到 循环');

  // 用 5 首假视图测下标选择，不碰真实状态
  const savedView = P.state.view;
  const savedMode = P.state.playMode;
  const savedPlaying = P.state.playing;
  const savedSel = P.state.sel;
  const view = [];
  for (let i = 0; i < 5; i++) view.push({ path: 'p' + i, name: 's' + i, base: 's' + i, meta: { duration: 60 } });
  P.state.view = view;
  P.state.sel = 4;
  P.state.playing = view[4];

  P.state.playMode = 'all';
  eq(P.nextIndex(1, false), 0, '循环：手动 n 在最后一首绕回第一首');
  eq(P.nextIndex(1, true), 0, '循环：最后一首播完回到第一首（不会再停）');
  eq(P.nextIndex(-1, false), 3, '循环：p 退一首');
  eq(P.nextIndex(-1, true), 3, '循环：p 一直退也是循环');

  eq(P.nextIndex(1, true), 0, '空视图之外：有歌时永远有下一首（-1 只表示空列表）');

  P.state.playMode = 'one';
  eq(P.nextIndex(1, true), 4, '单曲：播完还是这一首');
  eq(P.nextIndex(1, false), 0, '单曲：手动 n 照样切下一首');

  P.state.playMode = 'shuffle';
  P.state.shuffleDeck = [];
  P.state.playing = view[2];
  const picks = [];
  for (let i = 0; i < 40; i++) picks.push(P.nextIndex(1, true));
  ok(picks.every((k) => k >= 0 && k < 5), '随机：40 次取到的下标都合法', picks.join(','));
  ok(new Set(picks).size >= 3, '随机：确实会换歌而不是原地打转', '不同 ' + new Set(picks).size + ' 首');
  let same = 0;
  for (let i = 1; i < picks.length; i++) if (picks[i] === 2 && picks[i - 1] === 2) same++;
  ok(same <= 1, '随机：连续重播自己最多 1 次', '连续重复 ' + same + ' 次');

  P.state.shuffleDeck = [];
  const deck = P.refillShuffleDeck(2);
  eq(deck.length, 5, '随机：洗牌队列长度 = 曲目数');
  eq(deck[deck.length - 1], 2, '随机：当前这首排在牌堆最底（最后才可能重播）');

  P.state.playMode = 'shuffle';
  eq(P.helpItems().find((it) => it[0] === 'm')[1], '随机', '提示条 m 项显示当前模式');
  P.state.playMode = 'one';
  eq(P.helpItems().find((it) => it[0] === 'm')[1], '单曲', '换模式后提示条跟着变');

  P.state.view = savedView;
  P.state.playMode = savedMode;
  P.state.playing = savedPlaying;
  P.state.sel = savedSel;
  P.state.shuffleDeck = [];
}

console.log('\n== 远程库 song 形状 ==');
const remoteMod = require('../lib/remote');
{
  const s = remoteMod.toSong('http://h:1/base/', 'tok', true, '中V/眠', { name: '歌.flac', size: 1234, path: '中V/眠/歌.flac' });
  eq(s.path, 'remote:/中V/眠/歌.flac', '远程路径带 remote:/ 前缀');
  eq(s.relDir, path.join('中V', '眠'), '远程 relDir 用系统路径分隔符');
  eq(s.base, '歌', '远程 base 去掉扩展名');
  eq(s.ext, '.flac', '远程扩展名小写');
  eq(s.size, 1234, '远程 size 取自 API');
  ok(/\/media\?path=.*&mp3=1&t=tok$/.test(s.url), '远程 url 带转码参数与 token', s.url);
  ok(/\/api\/lyrics\?path=.*&t=tok$/.test(s.lyricUrl), '远程 lyricUrl 指向歌词接口', s.lyricUrl);
  const raw = remoteMod.toSong('http://h:1', 'tok', false, '', { name: 'a.mp3', size: 1, path: 'a.mp3' });
  ok(!/mp3=1/.test(raw.url), '关掉转码时 url 不带 mp3=1');
  eq(raw.relDir, '', '根目录的 relDir 为空串');
  const br = remoteMod.toSong('http://h:1', 'tok', true, '', { name: 'a.mp3', size: 1, path: 'a.mp3' }, 128);
  ok(/&br=128&t=tok$/.test(br.url), '指定码率时 url 带 br=128', br.url);
  ok(!/br=/.test(raw.url), '没给码率时 url 不带 br');
}

console.log('\n== 本地库 / 远程库切换 ==');
{
  const local = [
    { path: path.join('D:', 'Music', '本地A.mp3'), base: '本地A', ext: '.mp3', relDir: '流行', size: 1, mtime: 0 },
    { path: path.join('D:', 'Music', '本地B.mp3'), base: '本地B', ext: '.mp3', relDir: '流行', size: 1, mtime: 0 },
  ];
  const remote = [
    { path: 'remote:/中V/甲.flac', url: 'http://h/media?path=a&mp3=1&t=t', base: '甲', ext: '.flac', relDir: '中V', size: 9, mtime: 0 },
    { path: 'remote:/中V/眠/乙.flac', url: 'http://h/media?path=b&mp3=1&t=t', base: '乙', ext: '.flac', relDir: path.join('中V', '眠'), size: 9, mtime: 0 },
  ];
  const saved = {
    songs: P.state.songs, local: P.state.localSongs, remote: P.state.remoteSongs,
    lib: P.state.lib, dirs: P.state.dirs, view: P.state.view, dirFilter: P.state.dirFilter,
  };
  P.state.lib = 'local';
  P.state.localSongs = local;
  P.state.remoteSongs = remote;
  P.state.songs = local;
  P.state.dirFilter = null;
  P.rebuildDirs();
  P.applyFilter();

  eq(P.state.lib, 'local', '启动默认在本地库');
  ok(P.state.dirs.some((d) => d.name === '流行'), '本地库的分类来自本地歌');

  P.switchLib();
  eq(P.state.lib, 'remote', 'switchLib 切到了远程库');
  ok(P.state.songs === remote, '切库后 songs 换成远程数组（原对象，不复制）');
  eq(P.state.songs.length, 2, '远程歌一首不少');
  ok(P.state.dirs.some((d) => d.name === '中V'), '远程库的分类来自远程歌');
  ok(P.state.dirs.some((d) => d.name === path.join('中V', '眠')), '远程库也有多级分类');
  ok(P.helpItems().some(([k, d]) => k === 'r' && d === '本地'), '远程库里提示 r 回本地');

  // 标题与列表表头都要写「远程库」，不能还写本地目录名
  P.state.viewMode = 'list';   // 分类树只画在列表视图
  Object.defineProperty(process.stdout, 'columns', { value: 90, configurable: true });
  Object.defineProperty(process.stdout, 'rows', { value: 24, configurable: true });
  P.setFullRedraw(true);
  const chunks = [];
  const orig = process.stdout.write.bind(process.stdout);
  process.stdout.write = (s) => { chunks.push(String(s)); return true; };
  try { P.render(); } finally { process.stdout.write = orig; }
  const lines = chunks.join('').split(/\r?\n/).map((l) => l.replace(/\x1b\[[0-9;]*m/g, ''));
  ok(lines.some((l) => l.includes('♪ 远程库')), '标题显示「远程库」', lines.find((l) => l.includes('♪')) || '');
  ok(lines.some((l) => l.includes('远程库 2')), '分类树根节点写「远程库 2」');

  P.switchLib();
  eq(P.state.lib, 'local', '再切一次回到本地库');
  ok(P.state.songs === local, '回到本地后 songs 换回本地数组');
  ok(!P.state.dirs.some((d) => d.name === '中V'), '本地库里没有远程分类');

  P.state.remoteSongs = [];
  P.switchLib();
  eq(P.state.lib, 'local', '没配远程库时 r 不切换');

  Object.assign(P.state, {
    songs: saved.songs, localSongs: saved.local, remoteSongs: saved.remote,
    lib: saved.lib, dirs: saved.dirs, view: saved.view, dirFilter: saved.dirFilter,
  });
  P.rebuildDirs();
  P.applyFilter();
}

console.log('\n== 元数据磁盘缓存 ==');
const asyncChecks = (async () => {
  let rejected = null;
  try { await remoteMod.scanList({ base: 'http://127.0.0.1:1' }); } catch (e) { rejected = e.message; }
  ok(rejected && /token/.test(rejected), '远程库缺 token 时直接报错', rejected || '');

  // 远程库懒加载：启动不等网络，第一次按 r 才去抓；抓的过程中再按 r 不重复请求
  const origScan = remoteMod.scanList;
  const fakeRemote = [
    { path: 'remote:/x.flac', url: 'http://h/media?path=x&mp3=1&t=t', base: 'x', ext: '.flac', relDir: '', size: 1, mtime: 0 },
  ];
  let scanCalls = 0;
  remoteMod.scanList = async () => {
    scanCalls++;
    await new Promise((r) => setTimeout(r, 30));
    return fakeRemote;
  };
  const savedOpts = P.getOpts();
  const savedLib = {
    lib: P.state.lib, songs: P.state.songs, local: P.state.localSongs,
    remote: P.state.remoteSongs, view: P.state.view, dirs: P.state.dirs,
  };
  P.setOpts({ ...savedOpts, remote: 'http://h', remoteToken: 't' });
  P.state.lib = 'local';
  P.state.localSongs = [{ path: path.join('D:', 'Music', 'a.mp3'), base: 'a', ext: '.mp3', relDir: '', size: 1, mtime: 0 }];
  P.state.remoteSongs = [];
  P.state.songs = P.state.localSongs;
  P.rebuildDirs();
  P.applyFilter();

  P.switchLib();
  eq(P.state.lib, 'local', '远程库没连上时，按 r 先不切、只发起连接');
  P.switchLib();
  eq(scanCalls, 1, '连接过程中再按 r，不重复请求');
  await new Promise((r) => setTimeout(r, 90));
  eq(P.state.lib, 'remote', '远程库连上后自动切过去');
  ok(P.state.songs === fakeRemote, '切过去用的是刚抓到的远程数组');

  remoteMod.scanList = origScan;
  P.setOpts(savedOpts);
  Object.assign(P.state, savedLib);
  P.rebuildDirs();
  P.applyFilter();

  // 远程歌词：/api/lyrics 拿到就解析成行，404 就保持空
  {
    const saved = { playing: P.state.playing, lrc: P.state.lrc };
    const mk = (name) => remoteMod.toSong('http://h', 't', true, '', { name, size: 1, path: name });
    const realFetch = global.fetch;
    global.fetch = async () => ({ ok: true, status: 200, text: async () => '[00:01.00]第一句\n[00:02.00]第二句' });
    const a = mk('a.flac');
    P.state.playing = a;
    P.loadLyricsFor(a);
    await new Promise((r) => setTimeout(r, 25));
    ok(P.state.lrc && P.state.lrc.lines.length === 2, '远程歌词取回并解析成行');
    global.fetch = async () => ({ ok: false, status: 404, text: async () => '没有歌词' });
    const b = mk('b.flac');
    P.state.playing = b;
    P.loadLyricsFor(b);
    await new Promise((r) => setTimeout(r, 25));
    eq(P.state.lrc, null, '远程没有歌词时保持空');
    global.fetch = realFetch;
    Object.assign(P.state, saved);
  }

  const probeMod = require('../lib/probe');
  const cacheFile = path.join(tmp, 'meta-cache.json');
  const f = path.join(tmp, 'music', '01. A歌.mp3');
  const st = fs.statSync(f);

  // 伪造一条命中记录：size / mtime 与真实文件一致
  fs.writeFileSync(cacheFile, JSON.stringify({
    v: 1,
    files: { [f]: { size: st.size, mtimeMs: st.mtimeMs, meta: { ok: true, duration: 999, codec: 'cached' } } },
  }), 'utf8');

  probeMod.clear();
  eq(probeMod.openDisk(cacheFile), 1, '磁盘缓存载入 1 条');
  probeMod.resetStats();
  const hit = await probeMod.probe('ffprobe-not-needed', f);
  eq(hit.duration, 999, 'size+mtime 一致 → 直接用缓存，不起 ffprobe');
  eq(probeMod.stats.spawns, 0, '命中时 ffprobe 起进程数 = 0');
  eq(probeMod.stats.diskHits, 1, '统计里记了一次 diskHit');

  // 文件变了 → 缓存作废，必须重新探（这里故意用不存在的 ffprobe，走失败分支）
  const st2 = { size: st.size + 1, mtimeMs: st.mtimeMs };
  fs.writeFileSync(cacheFile, JSON.stringify({
    v: 1,
    files: { [f]: { size: st2.size, mtimeMs: st2.mtimeMs, meta: { ok: true, duration: 111 } } },
  }), 'utf8');
  probeMod.clear();
  probeMod.openDisk(cacheFile);
  probeMod.resetStats();
  const miss = await probeMod.probe('ffprobe-not-needed', f);
  eq(miss.ok, false, 'size 对不上 → 缓存作废，重新探测');
  ok(probeMod.stats.spawns >= 1, '作废后确实起了一次进程', String(probeMod.stats.spawns));
  ok(probeMod.stats.stale >= 1, '统计里记了一次 stale');

  // 写回是「临时文件 → 改名」，且只写有效元数据
  probeMod.clear();
  probeMod.openDisk(path.join(tmp, 'write-test.json'));
  probeMod.flushNow();
  ok(fs.existsSync(path.join(tmp, 'write-test.json')) === false, '没有新数据时不写盘');

  // forget：从磁盘缓存里摘掉一条（--selftest 造的 __selftest__.mp3 靠它清理，别留在用户缓存里）
  probeMod.clear();
  fs.writeFileSync(cacheFile, JSON.stringify({
    v: 1,
    files: { [f]: { size: st.size, mtimeMs: st.mtimeMs, meta: { ok: true, duration: 7 } } },
  }), 'utf8');
  probeMod.openDisk(cacheFile);
  eq(probeMod.diskSize(), 1, 'forget 前磁盘缓存里有 1 条');
  probeMod.forget(f);
  eq(probeMod.diskSize(), 0, 'forget 后该条从磁盘缓存里消失');
  probeMod.openDisk(null);   // 关掉磁盘缓存，别影响后面的用例

  // playSong 并发：慢的 load 回来时如果已经切歌，不能把后一次的状态改回去
  console.log('\n== 切歌并发 ==');
  {
    const slow = {
      volume: 80, state: 'paused', file: null, duration: 0, position: 0, calls: [],
      toggle() {}, seek() {}, setVolume() {}, stop() {}, pause() {}, resume() {}, dispose() {},
      load(f) {
        this.calls.push(f);
        this.file = f;
        this.state = 'playing';
        return new Promise((r) => setTimeout(r, f.includes('慢歌') ? 40 : 5));
      },
    };
    P.setBackend(slow);
    const a = { path: path.join(tmp, 'music', '慢歌.mp3'), meta: { duration: 100 } };
    const b = { path: path.join(tmp, 'music', '快歌.mp3'), meta: { duration: 100 } };
    P.state.view = [a, b];
    P.state.sel = 0;
    const p1 = P.playSong(a, 0);
    const p2 = P.playSong(b, 0, { follow: false });
    eq(P.state.loading, true, '载入中 state.loading = true');
    await Promise.all([p1, p2]);
    eq(P.state.playing.path, b.path, '连按两次 → 最终停在第二首');
    eq(slow.file, b.path, '后端最终载入的也是第二首');
    eq(P.state.loading, false, '载入结束 loading 复位');
    eq(P.state.sel, 0, 'follow:false（自动切歌）不把光标拽到正在播放那首');
    P.setBackend(makeStub());
  }

  // 远程歌首播要先等服务器转码，4 秒不够；本地歌保持快速失败
  console.log('\n== 远程歌的载入超时 ==');
  {
    const cap = { opts: null };
    const stub = {
      volume: 80, state: 'paused', file: null, duration: 0, position: 0, calls: [],
      toggle() {}, seek() {}, setVolume() {}, stop() {}, pause() {}, resume() {}, dispose() {},
      load(f, d, st, opts) {
        cap.opts = opts;
        this.calls.push(f);
        this.file = f;
        this.state = 'playing';
        return Promise.resolve();
      },
    };
    P.setBackend(stub);
    const remote = { path: 'remote:/a.mp3', url: 'https://example.invalid/media?path=a&mp3=1', name: 'a', meta: { duration: 10 } };
    const local = { path: path.join(tmp, 'music', '本地歌.mp3'), meta: { duration: 10 } };
    P.state.view = [remote, local];
    await P.playSong(remote, 0, { follow: false });
    eq(cap.opts.timeoutMs, 30000, '远程歌最多等 30 秒（首播要转码）');
    await P.playSong(local, 0, { follow: false });
    eq(cap.opts.timeoutMs, 4000, '本地歌仍是 4 秒');
    P.setBackend(makeStub());
  }
})();

console.log('\n== 列表显示名（未探测元数据时） ==');
{
  eq(P.displayName('05. 老歌5'), '老歌5', '去掉前导编号');
  eq(P.displayName('歌名 - 歌手 - 专辑'), '歌名', '「歌名 - 歌手 - 专辑」只留歌名');
  eq(P.displayName('歌名-歌手'), '歌名', '没有空格的连字符也切');
  eq(P.displayName('示例歌曲'), '示例歌曲', '本来就只有歌名 → 原样返回');
  eq(P.displayName(''), '', '空名不炸');
  eq(P.songLabel({ base: 'x - y' }), 'x', '还没探测元数据 → 用清洗后的文件名');
  eq(P.songLabel({ base: 'z', meta: { title: '标题' } }), '标题', '有 title → 优先 title');
}

console.log('\n== 搜索输入框 ==');
{
  const plain = (s) => s.replace(/\x1b\[[0-9;]*m/g, '');
  const savedIn = P.state.inputMode;
  const savedF = P.state.filter;
  const savedV = P.state.view;

  P.state.inputMode = true;
  P.state.filter = '';
  P.state.view = [{}, {}, {}];
  let l = P.renderHelp(60);
  eq(U.width(plain(l)), 59, '空输入时提示条宽 = cols-1（59）');
  ok(plain(l).includes('搜索'), '有「搜索」标签');
  ok(plain(l).includes('▏'), '空输入也有光标 ▏');
  ok(plain(l).includes('Enter 确认'), '保留按键说明');

  P.state.filter = '晴天';
  P.state.view = [{}, {}];
  l = P.renderHelp(60);
  ok(plain(l).includes('晴天'), '输入的内容显示在提示条上（不再只藏在顶部小字里）');
  ok(plain(l).includes('2 首'), '显示实时匹配数量');
  eq(U.width(plain(l)), 59, '有输入时宽度仍是 59');


  // 确认搜索后（已退出输入模式），条件与数量也要在底部提示条最前面
  P.state.inputMode = false;
  P.state.filter = '我的';
  P.state.view = [{}, {}, {}];
  const l2 = P.renderHelp(100);
  ok(plain(l2).includes('搜索「我的」'), '确认后底部仍显示搜索条件（不再只靠顶部小字）');
  ok(plain(l2).includes('3 首'), '并且带匹配数量');
  eq(U.width(plain(l2)), 99, '有搜索时提示条宽度仍是 99');
  P.state.filter = '很长很长的关键字一二三四五六七八九十';
  l = P.renderHelp(40);
  eq(U.width(plain(l)), 39, '40 列窄屏也正好 39，不超宽');

  P.state.inputMode = savedIn;
  P.state.filter = savedF;
  P.state.view = savedV;
}
console.log('\n== 记忆播放进度 ==');
{
  const view = [{ path: 'a' }, { path: 'b' }, { path: 'c' }];
  // 第三个参数 null = 命令行没给 --start；0 是合法值（明确从头放）
  eq(P.resumeTarget(view, { path: 'b', position: 42 }, null).index, 1, '回到上次那首（下标 1）');
  eq(P.resumeTarget(view, { path: 'b', position: 42 }, null).pos, 42, '从上次的位置 42s 接上');
  eq(P.resumeTarget(view, { path: 'b', position: 42 }, null).found, true, '标记找到了');
  eq(P.resumeTarget(view, { path: 'zzz', position: 42 }, null).index, 0, '歌不在了 → 回到第一首');
  eq(P.resumeTarget(view, { path: 'zzz', position: 42 }, null).found, false, '歌不在就不续播');
  eq(P.resumeTarget(view, { path: 'c', position: 42 }, 15).pos, 15, '--start 优先于上次进度');
  eq(P.resumeTarget(view, { path: 'a', position: 2 }, null).pos, 0, '开头 3 秒内不续播（当作从头）');
  eq(P.resumeTarget(view, { path: 'c', position: 2 }, 0).pos, 0, '--start 0 明确从头放（不被当成没给）');
  eq(P.resumeTarget(view, null, null).index, 0, '没有记录 → 第一首');
  eq(P.resumeTarget([], { path: 'a', position: 9 }, null).index, 0, '空视图不炸');
  if (process.platform === 'win32') {
    const abs = path.resolve('x.mp3');
    const v2 = [{ path: abs.toUpperCase() }];
    eq(P.resumeTarget(v2, { path: abs.toLowerCase(), position: 30 }, null).found, true, '路径大小写不同也能续播');
  }

  // playStateRecord：只算要写什么，不碰磁盘
  const b = makeStub();
  P.setBackend(b);
  const song = { path: 'X:/a.mp3', meta: { duration: 200 } };
  const savedPlaying = P.state.playing;
  P.state.playing = song;
  b.file = song.path; b.duration = 200; b.position = 42.6; b.volume = 65; b.speed = 1.5;
  const rec = P.playStateRecord();
  eq(rec.last.path, song.path, '记住是哪一首');
  eq(rec.last.position, 43, '记住当前进度（四舍五入到秒）');
  eq(rec.volume, 65, '记住音量');
  eq(rec.speed, 1.5, '记住倍速');
  ok(rec.viewMode === P.state.viewMode, '记住当前视图（歌词/列表）');

  // 分类也要记住：退出时在哪个文件夹，下次进来还是那个
  eq(P.playStateRecord().dirFilter, null, '没选分类时记 null（= 全部）');
  P.state.dirFilter = '示例分类';
  eq(P.playStateRecord().dirFilter, '示例分类', '记住当前分类');
  P.state.dirFilter = null;

  b.position = 1.2;
  eq(P.playStateRecord().last.position, 0, '开头 3 秒内记成 0');
  b.position = 197;
  eq(P.playStateRecord().last.position, 0, '结尾 5 秒内记成 0（下次从头听）');
  b.position = 88; b.file = 'X:/other.mp3';
  // 后端还没载入这首时不许动 last：否则启动瞬间退出会把上次进度抹成 0
  eq(P.playStateRecord().last, undefined, '后端载入的不是这首 → 不碰上次记录');
  eq(P.playStateRecord().volume, 65, '但音量倍速照旧记');
  P.state.playing = savedPlaying;

  eq(P.savePlayState(true), false, 'persist 关闭时 savePlayState 不写盘');
}
console.log('\n== 进度条 ==');
{
  const strip = (s) => s.replace(/\x1b\[[0-9;]*m/g, '');

  // 进度条：总宽应等于请求宽度，已播部分随比例增长
  const b0 = P.progressBar(0, 100, 20);
  const b50 = P.progressBar(50, 100, 20);
  const b100 = P.progressBar(100, 100, 20);
  eq(U.width(strip(b0)), 20, '进度条 0% 宽度 = 20');
  eq(U.width(strip(b50)), 20, '进度条 50% 宽度 = 20');
  eq(U.width(strip(b100)), 20, '进度条 100% 宽度 = 20');
  ok(U.width(strip(b50)) === U.width(strip(b0)), '进度条宽度不随进度抖动');
  ok(/\x1b\[38;5;44m/.test(b50), '已播部分有实心块颜色');
  ok(/\x1b\[38;5;236m/.test(b50), '未播部分是暗色');
}

console.log('\n== 歌词高亮（只高亮当前句） ==');
{
  const strip = (s) => s.replace(/\x1b\[[0-9;]*m/g, '');
  const stub = makeStub();
  stub.position = 6;   // 落在第二行歌词（5.5s 起）
  P.setBackend(stub);
  P.state.playing = P.state.songs[0];
  P.state.lrc = { lines: [
    { t: 1, text: '第一句歌词' },
    { t: 5.5, text: '第二句歌词' },
    { t: 9, text: '第三句歌词' },
  ] };
  P.state.viewMode = 'lyrics';
  Object.defineProperty(process.stdout, 'columns', { value: 80, configurable: true });
  Object.defineProperty(process.stdout, 'rows', { value: 24, configurable: true });
  P.setFullRedraw(true);
  const chunks = [];
  const orig = process.stdout.write.bind(process.stdout);
  process.stdout.write = (s) => { chunks.push(String(s)); return true; };
  try { P.render(); } finally { process.stdout.write = orig; }
  const frame = chunks.join('');
  const lineOf = (txt) => frame.split('\r\n').find((l) => strip(l).includes(txt)) || '';

  ok(/\x1b\[38;5;195m/.test(lineOf('第二句歌词')), '当前句用亮青 195 高亮');
  ok(!/\x1b\[38;5;241m/.test(lineOf('第二句歌词')), '当前句不是暗淡色');
  ok(/\x1b\[38;5;241m/.test(lineOf('第一句歌词')), '上一句是暗淡色');
  ok(/\x1b\[38;5;241m/.test(lineOf('第三句歌词')), '下一句也是暗淡色（不再提前高亮）');
  ok(!/\x1b\[38;5;250m/.test(lineOf('第三句歌词')), '下一句没有"提前浅色"');
  ok(!/\x1b\[38;5;226m/.test(frame), '没有黄色逐字高亮残留');
}

console.log('\n== 歌词索引延迟加载 ==');
{
  const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
  P.setBackend(makeStub());
  P.state.playing = P.state.songs[0];
  P.state.lrc = null;
  P.state.lyricsReady = false;
  P.setFullRedraw(true);
  const frame = (mode) => {
    Object.defineProperty(process.stdout, 'columns', { value: 100, configurable: true });
    Object.defineProperty(process.stdout, 'rows', { value: 24, configurable: true });
    P.state.viewMode = mode;
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { P.render(); } finally { process.stdout.write = orig; }
    return strip(chunks.join(''));
  };
  const listTxt = frame('list');
  const lyricTxt = frame('lyrics');
  ok(listTxt.includes('歌词加载中…'), '索引没建好时列表右栏提示「歌词加载中…」');
  ok(lyricTxt.includes('歌词加载中…'), '索引没建好时歌词视图提示「歌词加载中…」');
  ok(!lyricTxt.includes('没有找到歌词文件'), '加载中不误报「没有找到歌词文件」');
  P.rebuildLyricsIndex();
  const after = frame('lyrics');
  ok(!after.includes('歌词加载中…'), '建完索引后不再显示加载中');
  P.state.lyricsReady = true;
}

console.log('\n== 远程库没有歌词时别说「没有找到歌词文件」 ==');
{
  const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
  const prev = {
    lib: P.state.lib, songs: P.state.songs, view: P.state.view, sel: P.state.sel,
    playing: P.state.playing, lyricsIndex: P.state.lyricsIndex,
    lyricsReady: P.state.lyricsReady, lrc: P.state.lrc,
  };
  P.setBackend(makeStub());
  const remote = {
    path: 'remote:/中V/歌.mp3', url: 'https://example/media?path=a&mp3=1&t=x',
    base: '歌', name: '歌.mp3', ext: 'mp3', relDir: '中V', relPath: '中V/歌.mp3', size: 1024, mtime: 0,
  };
  P.state.lib = 'remote';
  P.state.songs = [remote];
  P.state.view = [remote];
  P.state.sel = 0;
  P.state.playing = remote;
  P.state.lyricsIndex = [];
  P.state.lyricsReady = true;
  P.state.lrc = null;
  P.setFullRedraw(true);
  const frame = (mode) => {
    Object.defineProperty(process.stdout, 'columns', { value: 100, configurable: true });
    Object.defineProperty(process.stdout, 'rows', { value: 24, configurable: true });
    P.state.viewMode = mode;
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { P.render(); } finally { process.stdout.write = orig; }
    return strip(chunks.join(''));
  };
  const lyr = frame('lyrics');
  const lst = frame('list');
  ok(lyr.includes('远程库没有歌词'), '歌词视图说「远程库没有歌词」');
  ok(!lyr.includes('没有找到歌词文件'), '不把远程库误报成没找到歌词文件');
  ok(lst.includes('远程库没有歌词'), '列表右栏同样说「远程库没有歌词」');
  Object.assign(P.state, prev);
}

console.log('\n== 渲染宽度 ==');
{
  const stub = makeStub();
  P.setBackend(stub);
  P.state.playing = P.state.songs[0];
  const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
  P.setFullRedraw(true);
  const frame = (cols, rows, mode) => {
    Object.defineProperty(process.stdout, 'columns', { value: cols, configurable: true });
    Object.defineProperty(process.stdout, 'rows', { value: rows, configurable: true });
    P.state.viewMode = mode;
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { P.render(); } finally { process.stdout.write = orig; }
    return chunks.join('').split('\r\n');
  };

  for (const cols of [100, 80, 60, 40]) {
    for (const mode of ['lyrics', 'list']) {
      const lines = frame(cols, 24, mode);
      const over = lines.filter((l) => U.width(strip(l)) > cols);
      ok(over.length === 0, `${cols} 列 ${mode} 视图无超宽行`,
        over.length ? `超宽 ${U.width(strip(over[0]))}` : '');
      ok(lines.length === 24, `${cols} 列 ${mode} 视图正好 24 行`, `${lines.length} 行`);
      const last = strip(lines[lines.length - 1]);
      ok(last.includes('空格'), `${cols} 列 ${mode} 提示行贴底`, `最后一行: ${last.trim().slice(0, 20)}`);
      ok(last.includes('m ') && last.includes(P.helpItems().find((it) => it[0] === 'm')[1]),
        `${cols} 列 ${mode} 提示条显示当前播放模式`, `最后一行: ${last.trim().slice(-20)}`);
    }
  }

  // 渲染层通过 live() 拿"当前" backend：换掉对象后必须立刻生效，不能留旧引用
  const bNew = { volume: 12, speed: 0.5, state: 'paused', file: 'X:/a.mp3', duration: 200, position: 88 };
  P.setBackend(bNew);
  const pl = P.progressLine(120, 88, 200);
  ok(pl.includes('vol 12'), '换掉 backend 后渲染用的是新对象（live 同步）', pl.replace(/\x1b\[[0-9;]*m/g, '').slice(0, 90));
  ok(pl.includes('0.5x'), '倍速也跟着新 backend', pl.replace(/\x1b\[[0-9;]*m/g, '').slice(0, 90));
  P.setBackend(stub);

  // --rendertest / --selftest 靠 ctx 传依赖，少一个字段只会让自检崩，平时看不出来
  const needCtx = ['state', 'opts', 'lrcDirs', 'backend', 'FFPROBE', 'rescan', 'watchDirs', 'cleanup', 'loadLyricsFor', 'render', 'setFullRedraw'];
  const missingCtx = needCtx.filter((k) => !(k in P.selftestCtx()));
  ok(missingCtx.length === 0, 'selftestCtx 字段齐全', missingCtx.join(','));

  // 提示行高亮 + 倍速可见
  const help = frame(100, 24, 'lyrics').pop();
  ok(/\x1b\[38;5;117m/.test(help) && /\x1b\[1m/.test(help), '提示行按键名亮青加粗');
  ok(/\x1b\[48;5;236m/.test(help), '提示行整行深灰底（状态条）');
  ok(/\x1b\[38;5;250m/.test(help), '提示行说明文字是浅灰');
  ok(strip(frame(80, 24, 'lyrics').pop()).includes('q 退出'), '80 列下仍显示 q 退出');
  for (const cols of [100, 80, 60, 40]) {
    const prog = frame(cols, 24, 'lyrics').find((l) => strip(l).includes('%')) || '';
    ok(/\b1x\b/.test(strip(prog)), `${cols} 列进度行显示倍速 1x`, strip(prog).trim().slice(-24));
  }

  // 列表视图也要有进度条，而且要在列表上方，不能被遮住
  for (const cols of [100, 80, 60, 40]) {
    const plain = frame(cols, 24, 'list').map(strip);
    const progIdx = plain.findIndex((l) => l.includes('%') && /\d+x/.test(l));
    ok(progIdx >= 0, `${cols} 列列表视图保留了进度条`);
    const firstListRow = plain.findIndex((l) => /^\s+▶?\s*\d+\s{2}/.test(l) || l.includes('│'));
    ok(firstListRow < 0 || progIdx < firstListRow, `${cols} 列进度条在列表上方，没被遮挡`,
      `进度第 ${progIdx + 1} 行，列表第 ${firstListRow + 1} 行`);
  }
}

console.log('\n== 窄屏、长目录名与空列表（回归） ==');
{
  // 这组是过去顶穿右栏/把提示条挤掉的现场：长 relDir 的 [标签]、多组组头、
  // 20 列堆叠、10 行终端、没有歌词的空列表。
  const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
  const stub = makeStub();
  P.setBackend(stub);
  const saved = { songs: P.state.songs, dirs: P.state.dirs, view: P.state.view, sel: P.state.sel, playing: P.state.playing, mode: P.state.viewMode, lrc: P.state.lrc, filter: P.state.dirFilter };
  const songs = [];
  const dirs = [{ name: '(根目录)', count: 0 }];
  for (let g = 0; g < 6; g++) {
    const top = '很长很长很长的一级分类' + g;
    const rel = top + path.sep + '很长很长很长的二级分类';
    for (let i = 0; i < 2; i++) {
      songs.push({ path: `X:/m/${g}/${i}.mp3`, name: 'n' + i, base: 'n' + i, relDir: rel, meta: { duration: 200, title: '一个特别特别长的歌曲名字用来测试截断' + i } });
    }
    dirs.push({ name: top, count: 0 }, { name: rel, count: 2 });
  }
  P.state.songs = songs;
  P.state.view = songs;
  P.state.dirs = dirs;
  P.state.sel = 1;
  P.state.playing = songs[1];
  P.state.lrc = null;
  P.state.filter = '';
  P.state.dirFilter = '';
  P.setFullRedraw(true);
  const frame = (cols, rows, mode) => {
    Object.defineProperty(process.stdout, 'columns', { value: cols, configurable: true });
    Object.defineProperty(process.stdout, 'rows', { value: rows, configurable: true });
    P.state.viewMode = mode;
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { P.render(); } finally { process.stdout.write = orig; }
    return chunks.join('').split('\r\n');
  };

  for (const cols of [100, 80, 60, 40, 20]) {
    for (const rows of [24, 10]) {
      for (const mode of ['list', 'lyrics']) {
        const lines = frame(cols, rows, mode);
        const over = lines.filter((l) => U.width(strip(l)) > cols);
        ok(over.length === 0, `${cols}×${rows} ${mode}：长目录/组头不超宽`,
          over.length ? `超宽 ${U.width(strip(over[0]))}：${strip(over[0]).slice(0, 30)}` : '');
        ok(lines.length === rows, `${cols}×${rows} ${mode}：整帧正好 ${rows} 行`, `${lines.length} 行`);
        ok(strip(lines[lines.length - 1]).includes('空格'), `${cols}×${rows} ${mode}：提示条仍在最后一行`,
          `最后一行: ${strip(lines[lines.length - 1]).trim().slice(0, 20)}`);
      }
    }
  }
  Object.assign(P.state, saved);
  P.state.filter = saved.filter || '';
}

console.log('\n== 差分重绘 ==');
{
  Object.defineProperty(process.stdout, 'columns', { value: 84, configurable: true });
  Object.defineProperty(process.stdout, 'rows', { value: 24, configurable: true });
  P.setFullRedraw(false);
  P.resetFrame();
  const capture = (fn) => {
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { fn(); } finally { process.stdout.write = orig; }
    return chunks.join('');
  };
  const f1 = capture(() => P.render());
  const f2 = capture(() => P.render());
  ok(f1.length > 500, '首帧写入了完整画面', `首帧 ${f1.length} 字节`);
  ok(f2.length < f1.length / 3, '第二帧只写变化的行', `第二帧 ${f2.length} 字节（首帧 ${f1.length}）`);
  ok(/\x1b\[\d+;1H/.test(f1 === f2 ? '' : f2) || f2.length === 0, '差分帧用光标定位而不是整屏重画');
  P.setFullRedraw(true);
}


console.log('\n== 渲染宽度：84 列 ==');
{
  const COLS = 84;

  const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
  P.setFullRedraw(true);   // 差分输出只写变化的行，测试要整帧
  for (const mode of ['lyrics', 'list']) {
    P.state.viewMode = mode;
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { P.render(); } finally { process.stdout.write = orig; }
    const lines = chunks.join('').split('\r\n');
    const over = lines.filter((l) => U.width(strip(l)) > COLS);
    ok(over.length === 0, `${mode} 视图无超宽行（宽度 ${COLS}）`, over.length ? `第一行超宽 ${U.width(strip(over[0]))}` : '');
    ok(lines.length <= 24, `${mode} 视图不超过终端高度`, `${lines.length} 行`);
  }
}

console.log('\n== 分类树 ==');
{
  P.setFullRedraw(true);
  const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
  Object.defineProperty(process.stdout, 'columns', { value: 60, configurable: true });
  Object.defineProperty(process.stdout, 'rows', { value: 30, configurable: true });
  const saved = { dirs: P.state.dirs, dirFilter: P.state.dirFilter, viewMode: P.state.viewMode };
  const sub = path.join('大分类', '小分类');
  const renderLines = () => {
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { P.render(); } finally { process.stdout.write = orig; }
    return chunks.join('').split('\r\n');
  };
  try {
    P.state.viewMode = 'list';
    P.state.dirs = [
      { name: '大分类', count: 2 },
      { name: sub, count: 1 },
      { name: '另一个分类名字很长很长很长很长', count: 5 },
    ];
    P.state.dirFilter = sub;
    const lines = renderLines();
    const plain = lines.map(strip);
    const idxOf2 = (arr, t) => arr.findIndex((l) => l.includes(t));
    const idxOf = (t) => plain.findIndex((l) => l.includes(t));
    const lineOf = (t) => plain.find((l) => l.includes(t)) || '';
    const root = `全部 ${P.state.songs.length}`;
    ok(idxOf(root) > 0 && idxOf(root) < idxOf('大分类 2'), '树从根节点「全部」开始', `第 ${idxOf(root) + 1} 行`);
    ok(idxOf('大分类 2') > idxOf(root), '一级分类在根节点下面');
    ok(idxOf('小分类 1') > idxOf('大分类 2'), '子分类排在父分类后面');
    ok(lineOf('大分类 2').includes('├─'), '有后续兄弟的分支画 ├─');
    ok(lineOf('另一个分类').includes('└─'), '同级最后一个画 └─');
    ok(lineOf('小分类 1').includes('└─'), '子分类也是分支');
    ok(/└─ 小分类 1/.test(lineOf('小分类 1')), '子分类不写全路径，只写自己的名字');
    ok(!plain.filter((l) => /[├└]─/.test(l)).some((l) => l.includes('大分类\\小分类')), '树里不再出现「父\\子」这种平铺写法');
    ok(lines[idxOf('小分类 1')].includes('\x1b[48;5;24m'), '当前分类反显');
    ok(!lines[idxOf('另一个分类')].includes('\x1b[48;5;24m'), '非当前分类不反显');
    ok(lines.every((l) => U.width(strip(l)) <= 60), '树形分类区不超宽');
    ok(lines.length === 30, '树形分类区不改变整帧行数', `${lines.length} 行`);

    // 纯竖排：一行一个分类，兄弟不拼行
    P.state.dirs = [
      { name: '纯音乐', count: 11 },
      { name: '其他', count: 3 },
      { name: '日V', count: 16 },
    ];
    P.state.dirFilter = null;
    const vs = renderLines().map(strip);
    const rowOf = (t) => vs[vs.findIndex((l) => l.includes(t))] || '';
    ok(!rowOf('纯音乐').includes('其他') && !rowOf('纯音乐').includes('日V'), '纯竖排：兄弟分类不拼在同一行', rowOf('纯音乐'));
    ok(idxOf2(vs, '其他') === idxOf2(vs, '纯音乐') + 1, '兄弟分类依次各占一行');
    ok(rowOf('纯音乐').includes('├─') && rowOf('日V').includes('└─'), '首尾兄弟分别画 ├─ 和 └─');

    // 分类多到放不下时退回单行导航条：树不能把正文挤没
    P.state.dirs = Array.from({ length: 80 }, (_, i) => ({ name: `分类${i}`, count: i + 1 }));
    const many = renderLines().map(strip);
    ok(many.some((l) => l.includes(' · ') && l.includes('分类0 1')), '分类太多 → 退回单行平铺');
    ok(!many.some((l) => l.includes('├─')), '退回平铺后没有树线');

    // 层数深到窄屏放不下时，树线自己也要截断，不能把行顶出屏幕
    Object.defineProperty(process.stdout, 'columns', { value: 40, configurable: true });
    P.state.dirs = [{ name: ['一层', '二层', '三层', '四层', '五层', '六层'].join(path.sep), count: 1 }];
    const deep = renderLines().map(strip);
    const widest = Math.max(...deep.map((l) => U.width(l)));
    ok(widest <= 40, '深目录在 40 列下也不超宽', `最宽 ${widest}`);

    // 歌词视图寸土寸金：分类树只画在列表视图里，歌词视图用第 1 行的分类名代替
    Object.defineProperty(process.stdout, 'columns', { value: 80, configurable: true });
    P.state.viewMode = 'lyrics';
    P.state.dirs = [{ name: '中V', count: 158 }, { name: path.join('中V', '眠'), count: 4 }];
    P.state.dirFilter = path.join('中V', '眠');
    const lyr = renderLines().map(strip);
    ok(!lyr.some((l) => l.includes('├─') || l.includes('└─')), '歌词视图不画分类树');
    ok(lyr[0].includes(path.join('中V', '眠')), '歌词视图第 1 行带出当前分类', lyr[0].trim());

    // 宽屏列表视图：树在左栏顶部，右栏歌词从树顶那一行就开始，不整块下移
    P.state.viewMode = 'list';
    const wide = renderLines();
    const rootIdx = wide.findIndex((l) => strip(l).includes('全部 '));
    ok(rootIdx > 0, '宽屏列表视图有分类树根节点', `第 ${rootIdx + 1} 行`);
    ok(wide[rootIdx].includes(' │ ') && strip(wide[rootIdx]).indexOf('全部') < strip(wide[rootIdx]).indexOf('│'),
      '树画在左栏顶部、分隔线左边', strip(wide[rootIdx]).slice(0, 40));
    ok(wide.slice(rootIdx + 1).some((l) => /[├└]─/.test(strip(l)) && l.includes(' │ ')),
      '子分类也留在左栏，右栏同时有歌词');

    // 60 列：放不下歌词就退成两列——树在左、歌曲在右（树不再压在列表上面）
    Object.defineProperty(process.stdout, 'columns', { value: 60, configurable: true });
    const narrow = renderLines();
    const nRoot = narrow.findIndex((l) => strip(l).includes('全部 '));
    const nLine = strip(narrow[nRoot] || '');
    ok(nRoot > 0 && nLine.includes(' │ ') && nLine.indexOf('全部') < nLine.indexOf('│'),
      '窄屏两列：树在左、歌曲在右', nLine.slice(0, 50));
    ok(nLine.split(' │ ').length === 2, '窄屏不放歌词，只有一条分隔线', nLine);
  } finally {
    P.state.dirs = saved.dirs;
    P.state.dirFilter = saved.dirFilter;
    P.state.viewMode = saved.viewMode;
  }
}

console.log('\n== 列表按文件夹分组 ==');
{
  P.setFullRedraw(true);
  const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
  Object.defineProperty(process.stdout, 'columns', { value: 80, configurable: true });
  Object.defineProperty(process.stdout, 'rows', { value: 30, configurable: true });
  const saved = {
    songs: P.state.songs, view: P.state.view, dirs: P.state.dirs, dirFilter: P.state.dirFilter,
    sel: P.state.sel, playing: P.state.playing, lrc: P.state.lrc, viewMode: P.state.viewMode,
  };
  const mk = (base, relDir, dur) => ({
    path: 'D:/demo/' + (relDir ? relDir + '/' : '') + base + '.mp3',
    base, relDir, size: 3000000, mtime: 1,
    meta: { ok: true, title: base, artist: '', album: '', codec: 'mp3',
      sampleRate: 44100, channels: 2, bitrate: 320000, duration: dur },
  });
  const renderLines = () => {
    const chunks = [];
    const orig = process.stdout.write.bind(process.stdout);
    process.stdout.write = (s) => { chunks.push(String(s)); return true; };
    try { P.render(); } finally { process.stdout.write = orig; }
    return chunks.join('').split('\r\n');
  };
  try {
    P.state.songs = [
      mk('根目录的歌', '', 200),
      mk('日V一', '日V', 210), mk('日V二', '日V', 220),
      mk('中V一', '中V', 230), mk('中V二', '中V', 240),
      mk('眠一', path.join('中V', '眠'), 250),
      mk('眠二', path.join('中V', '眠'), 260),
      mk('眠三', path.join('中V', '眠'), 270),
    ];
    P.state.dirFilter = null;
    P.rebuildDirs();
    P.applyFilter();
    P.state.viewMode = 'list';
    P.state.sel = 0;
    P.state.playing = P.state.view[0];
    P.state.lrc = null;

    const plain = renderLines().map(strip);
    const head = plain.findIndex((l) => l.includes('全部 · 8 首'));
    const after = plain.slice(head + 1);              // 表头之后才是「组头 + 歌」
    const idxA = (t) => after.findIndex((l) => l.includes(t));
    const rowOf = (t) => after.find((l) => l.includes(t)) || '';
    ok(head > 0, '列表有表头行', head + 1);
    ok(idxA('(根目录)') >= 0 && idxA('(根目录)') < idxA('日V'), '根目录组排在最前');
    ok(idxA('日V') < idxA('中V'), '组头按文件夹的树序排');
    ok(rowOf('日V').includes('├─') && rowOf('中V').includes('└─'), '组头之间画 ├─/└─', rowOf('中V').trim());
    ok(idxA('眠') > idxA('中V'), '子文件夹组排在父文件夹组后面');
    ok(rowOf('眠').includes('└─') && !rowOf('眠').includes('中V'), '子组头只写自己名字', rowOf('眠').trim());

    const indentOf = (t) => (rowOf(t).match(/^ */) || [''])[0].length;
    // 三列布局里歌在中间那栏：先按分隔线切出歌曲列，再量缩进/时长，否则量到的是左栏的树
    const songCell = (l) => (l.split(' │ ')[1] || '');
    const leadCols = (s) => (s.match(/^ */) || [''])[0].length;
    ok(leadCols(songCell(rowOf('眠一'))) === leadCols(songCell(rowOf('日V一'))) + 2, '子组的歌比顶层组的歌多缩两格',
      `${leadCols(songCell(rowOf('日V一')))} → ${leadCols(songCell(rowOf('眠一')))}`);
    ok(after.some((l) => /^\s+\u25b6?\s*\d+\s+中V一/.test(songCell(l)) || /中V一/.test(songCell(l))), '歌挂在组头下面');

    // 时长列必须是一条竖线：缩进加宽多少，名称区就少多少
    const songLines = after.map(songCell).filter((c) => /\d{2}:\d{2}/.test(c));
    // 中文一个字占两列：必须用显示宽度量，不能用 JS 下标
    const durCols = songLines.map((c) => { const m = c.match(/\d{2}:\d{2}/g); const last = m[m.length - 1]; return U.width(c.slice(0, c.lastIndexOf(last))); });
    ok(songLines.length >= 6, '取到全部 6 条歌行', songLines.length);
    ok(new Set(durCols).size === 1, '缩进不同的组，时长仍对齐在同一列', durCols.join(','));

    // 只剩一个分组时（比如已选中「眠」）不画组头，歌也不缩进
    P.state.dirFilter = path.join('中V', '眠');
    P.applyFilter();
    const one = renderLines().map(strip);
    const oneHead = one.findIndex((l) => l.includes('· 3 首'));
    const oneSongs = one.slice(oneHead + 1).map(songCell).filter((c) => /\d{2}:\d{2}/.test(c));
    ok(oneSongs.length === 3, '只剩一组时列出 3 首', oneSongs.length);
    ok(!oneSongs.some((c) => /[├└]─/.test(c)), '只剩一组时不画组头');
    ok(oneSongs.every((c) => c.startsWith(' ')), '只剩一组时歌不额外缩进');

    // 序号是「整张列表里的第几首」：滚动之后不能从 1 重新数
    P.state.songs = Array.from({ length: 40 }, (_, i) => mk('第' + (i + 1) + '首', '', 200));
    P.state.dirFilter = null;
    P.rebuildDirs();
    P.applyFilter();
    P.state.sel = 30;
    P.state.playing = P.state.view[30];
    const deep = renderLines().map(strip);
    const nums = deep.map(songCell).map((c) => (c.match(/^\s*(?:\u25b6)?\s*(\d+)\s/) || [])[1]).filter(Boolean).map(Number);
    ok(nums.length > 3 && nums[0] > 1, '列表滚到后面时序号不从 1 重新开始', nums.join(','));
    ok(nums.every((n, i) => i === 0 || n === nums[i - 1] + 1), '滚动后的序号仍然连续');
    const curLine = deep.find((l) => songCell(l).includes('\u25b6'));
    ok(/\u25b6\s*31\s/.test(songCell(curLine || '')), '正在播的那首序号 = 它在列表里的位置（31）', songCell(curLine || '').trim());
  } finally {
    P.state.songs = saved.songs;
    P.state.view = saved.view;
    P.state.dirs = saved.dirs;
    P.state.dirFilter = saved.dirFilter;
    P.state.sel = saved.sel;
    P.state.playing = saved.playing;
    P.state.lrc = saved.lrc;
    P.state.viewMode = saved.viewMode;
  }
}

// 异步块（磁盘缓存要等 Promise）跑完再汇总
(asyncChecks || Promise.resolve()).then(() => {
  // Windows 上偶尔会有句柄还没放掉（杀毒扫描、上一段的 ffprobe 子进程），rm 会 EPERM；
  // 重试几次比让整套测试挂在一个清理动作上强
  fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  console.log('\n== 歌词索引增量重建 ==');
  {
    const tmpLrc = fs.mkdtempSync(path.join(os.tmpdir(), 'tp-lrc-inc-'));
    const mk = (n, b) => fs.writeFileSync(path.join(tmpLrc, n), b, 'utf8');
    mk('a.lrc', '[00:00.00]A\n');
    mk('b.lrc', '[00:00.00]B\n');
    mk('c.lrc', '[00:00.00]C\n');

    lyrics.clearIndexCache();
    let idx = lyrics.buildIndex([tmpLrc]);
    let st = lyrics.buildStats();
    eq(idx.length, 3, '首次建索引得到 3 个');
    eq(st.parsed, 3, '首次全部要解析');
    eq(st.reused, 0, '首次没有可复用的');

    idx = lyrics.buildIndex([tmpLrc]);
    st = lyrics.buildStats();
    eq(idx.length, 3, '再跑一次还是 3 个');
    eq(st.parsed, 0, '没改动 → 零解析（本次优化的核心）');
    eq(st.reused, 3, '没改动 → 全部复用');

    // 改一个：必须让 mtime 明确变化，否则按设计会当成没改
    const t0 = Date.now();
    while (Date.now() - t0 < 25) { /* 等 mtime 跨过一个时间片 */ }
    mk('b.lrc', '[00:00.00]B改过\n[00:05.00]第二行\n');
    idx = lyrics.buildIndex([tmpLrc]);
    st = lyrics.buildStats();
    eq(st.parsed, 1, '改 1 个 → 只解析那 1 个');
    eq(st.reused, 2, '其余 2 个照旧复用');
    const changed = idx.find((i) => i.stem === 'b');
    eq(changed && changed.lineCount, 2, '改后的内容真的生效了');

    // 删一个：索引和缓存都要跟着减
    fs.unlinkSync(path.join(tmpLrc, 'c.lrc'));
    idx = lyrics.buildIndex([tmpLrc]);
    eq(idx.length, 2, '删掉一个后索引剩 2 个');
    st = lyrics.buildStats();
    eq(st.files, 2, '已删的文件不再出现在统计里');
    eq(st.reused, 2, '剩下的全部复用');

    // force：绕过缓存
    idx = lyrics.buildIndex([tmpLrc], { force: true });
    st = lyrics.buildStats();
    eq(st.parsed, 2, 'force → 全部重新解析');
    eq(st.reused, 0, 'force → 一个都不复用');

    fs.rmSync(tmpLrc, { recursive: true, force: true });
    lyrics.clearIndexCache();
  }

  console.log('\n== 均衡器（10 段 + 前置/低音/高音/限幅）与 100% 以上音量 ==');
  {
    const EQ = require('../lib/eq');
    const zeros = () => new Array(10).fill(0);
    eq(EQ.filterFor({ on: true, gains: zeros() }), '', '全平 + 开启 → 空滤镜');
    eq(EQ.filterFor({ on: false, gains: [3, 0, 0, 0, 0, 0, 0, 0, 0, 0] }), '', '关闭 → 空滤镜');
    ok(EQ.filterFor({ on: true, gains: [3, 0, 0, 0, 0, 0, 0, 0, 0, 0] }).includes('equalizer=f=31:t=q:w=1:g=3'), '31Hz +3 dB');
    ok(EQ.filterFor({ on: true, gains: [3, 0, -2, 0, 0, 0, 0, 0, 0, 0] }).includes('equalizer=f=125:t=q:w=1:g=-2'), '125Hz -2 dB');
    eq(EQ.filterFor({ on: true, gains: [3, 0, -2, 0, 0, 0, 0, 0, 0, 0] }).split(',').length, 2, '只有非零段进滤镜');
    eq(EQ.filterFor({ on: true, gains: zeros(), preamp: 6 }), 'volume=6dB', '前置增益单独成串');
    ok(EQ.filterFor({ on: true, gains: zeros(), bass: 4 }).includes('bass=g=4:f=110:w=0.6'), '低音架');
    ok(EQ.filterFor({ on: true, gains: zeros(), treble: -3 }).includes('treble=g=-3:f=3500:w=0.6'), '高音架');
    ok(EQ.filterFor({ on: true, gains: zeros(), limit: true }).includes('alimiter=limit=0.98'), '限幅器');
    eq(EQ.filterFor({ on: false, limit: true }), 'alimiter=limit=0.98', '关闭均衡器时限幅器仍生效');
    eq(EQ.clampGain(99), 12, '增益上限 +12');
    eq(EQ.clampGain(-99), -12, '增益下限 -12');
    eq(EQ.clampGain('x'), 0, '非数字当 0');
    eq(EQ.isFlat({ on: true }), true, '全平 isFlat');
    eq(EQ.isFlat({ on: true, bass: 1 }), false, '有低音增益就不是 flat');
    eq(EQ.normalizeGains([1]).length, 10, '缺的段补 0（10 段）');
    eq(EQ.normalize({ gains: [1, 2] }).gains[1], 2, 'normalize 收 gains');

    // 后端钳位：上限来自 volumeMax，而不是写死的 130 / 100
    const { MpvBackend } = require('../lib/backend-mpv');
    const m = new MpvBackend({ exe: 'x', volume: 250, volumeMax: 300 });
    eq(m.volume, 250, 'mpv 允许 250%');
    eq(m.volumeMax, 300, 'mpv 记住上限 300');
    m.setVolume(400);
    eq(m.volume, 300, 'mpv 超过上限钳到 300');

    // 音量步长：100% 以上 10 一格
    const b = P.getBackend();
    b.volume = 100;
    b.calls.length = 0;
    P.handleKey('+');
    eq(b.volume, 110, '100% 以上 → +10');
    P.handleKey('-');
    eq(b.volume, 100, '100% 以上 → -10');

    // 面板：e 开、↑↓ 选项、←→ 调 1 dB、空格开关、e 关；限幅器由 ←→ 切换
    P.state.eqGains = zeros();
    P.state.eqPreamp = 0;
    P.state.eqBass = 0;
    P.state.eqTreble = 0;
    P.state.eqLimit = false;
    P.state.eqOn = false;
    b.calls.length = 0;
    P.handleKey('e');
    ok(!!P.state.eqPanel && P.state.eqPanel.sel === 0, 'e 打开面板（选中前置增益）');
    P.handleKey('\x1b[C');
    eq(P.state.eqPreamp, 1, '→ 前置 +1 dB');
    P.handleKey('\x1b[D');
    eq(P.state.eqPreamp, 0, '← 前置 -1 dB');
    P.handleKey('\x1b[B');
    eq(P.state.eqPanel.sel, 1, '↓ 选到 31 Hz');
    P.handleKey('\x1b[C');
    eq(P.state.eqGains[0], 1, '→ 加 1 dB');
    P.handleKey('\x1b[D');
    eq(P.state.eqGains[0], 0, '← 减 1 dB');
    P.state.eqPanel.sel = 13;
    P.handleKey('\x1b[C');
    eq(P.state.eqLimit, true, '限幅器用 ←→ 切换');
    P.handleKey(' ');
    eq(P.state.eqOn, true, '空格打开均衡器');
    ok(b.calls.some((c) => c.startsWith('eq:on')), '空格调用了 setEq(...)');
    P.handleKey(' ');
    eq(P.state.eqOn, false, '空格再按关闭');
    P.handleKey('e');
    eq(P.state.eqPanel, null, 'e 关闭面板');
  }

  console.log('\n== 均衡器面板的渲染 ==');
  {
    const renderAt = (cols, rows) => {
      Object.defineProperty(process.stdout, 'columns', { value: cols, configurable: true });
      Object.defineProperty(process.stdout, 'rows', { value: rows, configurable: true });
      P.setFullRedraw(true);
      const chunks = [];
      const orig = process.stdout.write.bind(process.stdout);
      process.stdout.write = (x) => { chunks.push(String(x)); return true; };
      try { P.render(); } finally { process.stdout.write = orig; }
      return chunks.join('').split(/\r?\n/).map((l) => l.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, ''));
    };
    P.state.eqPanel = { sel: 1 };
    P.state.eqOn = true;
    P.state.eqGains = [0, 3, 0, 0, 0, 0, 0, 0, 0, -2];
    P.state.eqPreamp = 2;
    P.state.eqBass = 4;
    P.state.eqTreble = 0;
    P.state.eqLimit = true;
    const lines = renderAt(100, 24);
    ok(lines.some((l) => l.includes('均衡器')), '面板有标题');
    const all = lines.join('\n');
    ok(['前置增益', '31 Hz', '125 Hz', '1 kHz', '16 kHz', '低音', '高音', '限幅器'].every((x) => all.includes(x)), '14 个控件都列出来');
    ok(lines.some((l) => l.includes('▶') && l.includes('31 Hz')), '选中段有 ▶ 标记');
    ok(lines.some((l) => l.includes(' +3 dB')), '正值带 + 号');
    ok(lines.some((l) => l.includes(' -2 dB')), '负值带 - 号');
    ok(lines.some((l) => l.includes('限幅器') && /限幅器\s+开/.test(l)), '限幅器显示开');
    ok(lines.some((l) => l.includes('空格') && l.includes('e 关闭')), '底部有面板键位');
    // 窗口滚动：选中最后一行时列表跟过去
    P.state.eqPanel = { sel: 13 };
    const scrolled = renderAt(100, 18).join('\n');
    ok(scrolled.includes('限幅器'), '窗口跟随到末尾');
    // 窄屏：面板行也不能超宽
    const narrow = renderAt(40, 20).filter((l) => l.trim());
    ok(narrow.every((l) => U.width(l) <= 40), '40 列下面板不超宽', narrow.find((l) => U.width(l) > 40) || '');
    P.state.eqPanel = null;
    P.state.eqOn = false;
    P.state.eqGains = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    P.state.eqPreamp = 0;
    P.state.eqBass = 0;
    P.state.eqTreble = 0;
    P.state.eqLimit = false;
    P.state.dirty = true;
  }

  console.log('\n== 导出面（少一个导出，调用方只会拿到 undefined，不会报错）==');
  {
    const surface = (o) => Object.keys(o).sort().join(',');
    eq(surface(require('../lib/paths')), 'pathKey', 'paths.js 只导出 pathKey');
    eq(surface(require('../lib/remote')), 'fetchText,scanList,toSong', 'remote.js 导出 scanList / toSong / fetchText');
    eq(surface(require('../lib/library')), 'AUDIO_EXT,scan', 'library.js 导出 scan / AUDIO_EXT');
    ok(surface(require('../lib/eq')).includes('filterFor'), 'eq.js 导出 filterFor');
  }

  console.log('\n== 一次性配置写入：写盘失败不能谎报成功 ==');
  {
    // 复制一份 player.js + lib 到临时目录，放一个读坏的 config.json 再跑子进程：
    // 绝不碰仓库里真实的 config.json。
    const cp = require('child_process');
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'tp-cli-'));
    fs.copyFileSync(path.join(__dirname, '..', 'player.js'), path.join(root, 'player.js'));
    fs.cpSync(path.join(__dirname, '..', 'lib'), path.join(root, 'lib'), { recursive: true });
    fs.mkdirSync(path.join(root, 'music'), { recursive: true });
    const broken = path.join(root, 'config.json');
    const run = (args) => {
      fs.writeFileSync(broken, '{坏配置', 'utf8');
      const r = cp.spawnSync(process.execPath, [path.join(root, 'player.js'), ...args], { encoding: 'utf8' });
      return { code: r.status, out: String(r.stdout || '') + String(r.stderr || ''), cfg: fs.readFileSync(broken, 'utf8') };
    };
    const a = run(['--set-dir', path.join(root, 'music')]);
    eq(a.code, 1, '--set-dir 写盘失败退出码 1');
    eq(a.cfg, '{坏配置', '--set-dir 写盘失败不覆盖原配置');
    ok(!a.out.includes('默认音乐目录已设为'), '--set-dir 写盘失败不打印成功提示');
    const b = run(['--set-remote', 'http://example.test', '--remote-token', 't']);
    eq(b.code, 1, '--set-remote 写盘失败退出码 1');
    ok(!b.out.includes('远程库已设为'), '--set-remote 写盘失败不打印成功提示');
    const c = run(['--forget']);
    eq(c.code, 1, '--forget 写盘失败退出码 1');
    ok(!c.out.includes('已忘掉上次播放进度'), '--forget 写盘失败不打印成功提示');
    fs.rmSync(root, { recursive: true, force: true });
  }

  console.log(`\n结果: ${pass} 通过 / ${fail} 失败`);
  if (fail) { for (const f of failures) console.log('  - ' + f); process.exit(1); }
  process.exit(0);
});
