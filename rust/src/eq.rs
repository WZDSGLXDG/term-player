//! 均衡器：10 段图形 EQ + 前置增益 + 低/高音架 + 可选限幅。
//! 只负责拼 libavfilter 的 af 串，给 mpv 用。逐条对齐 Node lib/eq.js。

use serde_json::Value;

pub const BANDS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const DEFAULT_GAINS: [i32; 10] = [0; 10];
pub const MIN_GAIN: i32 = -12;
pub const MAX_GAIN: i32 = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EqKind {
    Preamp,
    Band(usize),
    Bass,
    Treble,
    Limit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EqItem {
    pub kind: EqKind,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EqState {
    pub on: bool,
    pub gains: [i32; 10],
    pub preamp: i32,
    pub bass: i32,
    pub treble: i32,
    pub limit: bool,
}

impl Default for EqState {
    fn default() -> Self {
        Self {
            on: false,
            gains: DEFAULT_GAINS,
            preamp: 0,
            bass: 0,
            treble: 0,
            limit: false,
        }
    }
}

impl EqState {
    pub fn value_of(&self, item: &EqItem) -> i32 {
        match item.kind {
            EqKind::Preamp => self.preamp,
            EqKind::Band(i) => self.gains[i],
            EqKind::Bass => self.bass,
            EqKind::Treble => self.treble,
            EqKind::Limit => {
                if self.limit {
                    1
                } else {
                    0
                }
            }
        }
    }
}

/// 静态控件列表：前置 / 10 段 / 低音 / 高音 / 限幅器。标签只在这里生成一次。
pub fn items() -> Vec<EqItem> {
    let mut out = vec![EqItem {
        kind: EqKind::Preamp,
        label: "前置增益".to_string(),
    }];
    for (i, hz) in BANDS.iter().enumerate() {
        let label = if *hz >= 1000 {
            format!("{} kHz", hz / 1000)
        } else {
            format!("{} Hz", hz)
        };
        out.push(EqItem {
            kind: EqKind::Band(i),
            label,
        });
    }
    out.push(EqItem {
        kind: EqKind::Bass,
        label: "低音".to_string(),
    });
    out.push(EqItem {
        kind: EqKind::Treble,
        label: "高音".to_string(),
    });
    out.push(EqItem {
        kind: EqKind::Limit,
        label: "限幅器".to_string(),
    });
    out
}

/// JS `Math.round`：.5 向正无穷取整（Rust 的 round 是远离零）。
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

pub fn clamp_gain(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let n = js_round(v).clamp(MIN_GAIN as f64, MAX_GAIN as f64);
    n as i32
}

pub fn normalize_gains(list: &[f64]) -> [i32; 10] {
    let mut out = DEFAULT_GAINS;
    for (i, g) in list.iter().enumerate().take(out.len()) {
        out[i] = clamp_gain(*g);
    }
    out
}

pub fn gains_from_value(list: &Value) -> [i32; 10] {
    let Some(arr) = list.as_array() else {
        return DEFAULT_GAINS;
    };
    let nums: Vec<f64> = arr.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect();
    normalize_gains(&nums)
}

pub fn is_flat(eq: &EqState) -> bool {
    eq.preamp == 0 && eq.bass == 0 && eq.treble == 0 && eq.gains.iter().all(|g| *g == 0)
}

fn fmt_num(v: i32) -> String {
    v.to_string()
}

/// mpv 的 af：前置增益 -> 各段 -> 低/高音架 -> 限幅。
/// 限幅器独立于总开关：EQ 关着也能单独开。
pub fn filter_for(eq: &EqState) -> String {
    let mut parts: Vec<String> = Vec::new();
    if eq.on {
        if eq.preamp != 0 {
            parts.push(format!("volume={}dB", fmt_num(eq.preamp)));
        }
        for (i, g) in eq.gains.iter().enumerate() {
            if *g != 0 {
                parts.push(format!(
                    "equalizer=f={}:t=q:w=1:g={}",
                    BANDS[i],
                    fmt_num(*g)
                ));
            }
        }
        if eq.bass != 0 {
            parts.push(format!("bass=g={}:f=110:w=0.6", fmt_num(eq.bass)));
        }
        if eq.treble != 0 {
            parts.push(format!("treble=g={}:f=3500:w=0.6", fmt_num(eq.treble)));
        }
    }
    if eq.limit {
        parts.push("alimiter=limit=0.98".to_string());
    }
    parts.join(",")
}

/// 从配置/命令行一侧的零散值收成一份（缺省都是"不动"）。
pub fn from_fields(
    on: bool,
    gains: [i32; 10],
    preamp: i32,
    bass: i32,
    treble: i32,
    limit: bool,
) -> EqState {
    EqState {
        on,
        gains: normalize_gains(&gains.map(|g| g as f64)),
        preamp: clamp_gain(preamp as f64),
        bass: clamp_gain(bass as f64),
        treble: clamp_gain(treble as f64),
        limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_independent_limiter() {
        let mut eq = EqState {
            limit: true,
            ..EqState::default()
        };
        assert_eq!(filter_for(&eq), "alimiter=limit=0.98");
        eq.on = true;
        assert_eq!(filter_for(&eq), "alimiter=limit=0.98");
    }

    #[test]
    fn filter_order_matches_node() {
        let eq = EqState {
            on: true,
            gains: [3, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            preamp: 2,
            bass: -1,
            treble: 4,
            limit: true,
        };
        assert_eq!(
            filter_for(&eq),
            "volume=2dB,equalizer=f=31:t=q:w=1:g=3,bass=g=-1:f=110:w=0.6,treble=g=4:f=3500:w=0.6,alimiter=limit=0.98"
        );
    }

    #[test]
    fn clamp_rounding() {
        assert_eq!(clamp_gain(0.5), 1);
        assert_eq!(clamp_gain(-0.5), 0);
        assert_eq!(clamp_gain(99.0), 12);
        assert_eq!(clamp_gain(f64::NAN), 0);
    }

    #[test]
    fn items_have_14_entries() {
        let it = items();
        assert_eq!(it.len(), 14);
        assert_eq!(it[1].label, "31 Hz");
        assert_eq!(it[10].label, "16 kHz");
        assert_eq!(it[13].label, "限幅器");
    }
}
