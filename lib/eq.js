'use strict';
// 均衡器：10 段图形 EQ + 前置增益 + 低/高音架 + 可选限幅。
// 只负责拼 libavfilter 的 af 串，给 mpv 用。

const BANDS = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const DEFAULT_GAINS = BANDS.map(() => 0);
const MIN_GAIN = -12;
const MAX_GAIN = 12;

// 面板控件（静态）：前置 / 10 段 / 低音 / 高音 / 限幅器。标签只在这里生成一次。
const ITEMS = [
  { k: 'preamp', label: '前置增益' },
  ...BANDS.map((hz, i) => ({ k: 'band', i, label: hz >= 1000 ? hz / 1000 + ' kHz' : hz + ' Hz' })),
  { k: 'bass', label: '低音' },
  { k: 'treble', label: '高音' },
  { k: 'limit', label: '限幅器' },
];

// 取某个控件在当前设置里的值：面板绘制与按键调整共用同一套字段映射。
function valueOf(eq, it) {
  if (it.k === 'preamp') return eq.preamp;
  if (it.k === 'band') return eq.gains[it.i];
  if (it.k === 'bass') return eq.bass;
  if (it.k === 'treble') return eq.treble;
  return eq.limit ? 1 : 0;
}

function clampGain(v) {
  const n = Math.round(Number(v));
  if (!Number.isFinite(n)) return 0;
  return Math.max(MIN_GAIN, Math.min(MAX_GAIN, n));
}

function normalizeGains(list) {
  const out = DEFAULT_GAINS.slice();
  if (Array.isArray(list)) {
    for (let i = 0; i < out.length && i < list.length; i++) out[i] = clampGain(list[i]);
  }
  return out;
}

// 把配置/参数里的零散字段收成一份，缺省都是“不动”。
function normalize(src = {}) {
  return {
    on: src.on === true,
    gains: normalizeGains(src.gains),
    preamp: clampGain(src.preamp),
    bass: clampGain(src.bass),
    treble: clampGain(src.treble),
    limit: src.limit === true,
  };
}

function isFlat(eq) {
  const e = normalize(eq);
  return e.preamp === 0 && e.bass === 0 && e.treble === 0 && e.gains.every((g) => g === 0);
}

// mpv 的 af：前置增益 -> 各段 -> 低/高音架 -> 限幅
function filterFor(eq) {
  const e = normalize(eq);
  const parts = [];
  // 限幅器是保护措施，独立于总开关：EQ 关着也能单独开
  if (e.on) {
    if (e.preamp) parts.push(`volume=${e.preamp}dB`);
    e.gains.forEach((g, i) => {
      if (g) parts.push(`equalizer=f=${BANDS[i]}:t=q:w=1:g=${g}`);
    });
    if (e.bass) parts.push(`bass=g=${e.bass}:f=110:w=0.6`);
    if (e.treble) parts.push(`treble=g=${e.treble}:f=3500:w=0.6`);
  }
  if (e.limit) parts.push('alimiter=limit=0.98');
  return parts.join(',');
}

module.exports = {
  BANDS,
  ITEMS,
  DEFAULT_GAINS,
  MIN_GAIN,
  MAX_GAIN,
  valueOf,
  clampGain,
  normalizeGains,
  normalize,
  isFlat,
  filterFor,
};

