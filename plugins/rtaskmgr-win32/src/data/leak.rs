//! "Memory only grows" leak flagging (idea only, own code). Each process is
//! sampled at most once per `SAMPLE_EVERY_SECS` into a bounded window; a flag
//! needs a long span, a large absolute *and* relative growth, mostly
//! non-decreasing steps, and no big give-back at the end — the guards that
//! keep a cache warming up, a one-off allocation, or a sawtooth allocator
//! from being called a leak. It is a hint with a stated reason, not a verdict.
use std::collections::{HashMap, VecDeque};

pub const SAMPLE_EVERY_SECS: u32 = 10;
pub const WINDOW_SECS: u32 = 1800; // keep 30 min of samples per process
pub const MIN_SPAN_SECS: u32 = 600; // never judge on less than 10 min
pub const MIN_SAMPLES: usize = 20;
pub const MIN_GROWTH: u64 = 64 << 20; // and at least 64 MiB…
pub const MIN_GROWTH_PCT: u64 = 25; // …and at least +25% over the start

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flag {
    pub from: u64, // median of the first samples, bytes
    pub to: u64,   // median of the last samples, bytes
    pub span_secs: u32,
}

impl Flag {
    pub fn grew(&self) -> u64 {
        self.to.saturating_sub(self.from)
    }
    /// The reason shown to the user, with the numbers it rests on.
    pub fn reason(&self) -> String {
        let mb = |b: u64| b / (1 << 20);
        tf!("Память только растёт: {} → {} МБ за {} мин (+{} МБ), похоже на утечку", "Memory only grows: {} → {} MB over {} min (+{} MB), looks like a leak", ja: "メモリが増え続けています: {} → {} MB ({} 分、+{} MB)、リークの可能性", pt: "A memória só cresce: {} → {} MB em {} min (+{} MB), parece vazamento", zh: "内存只涨不跌：{} → {} MB，{} 分钟内 +{} MB，疑似泄漏", es: "La memoria solo crece: {} → {} MB en {} min (+{} MB), parece una fuga", de: "Speicher wächst nur: {} → {} MB in {} Min. (+{} MB), sieht nach Leck aus", fr: "La mémoire ne fait que croître : {} → {} Mo en {} min (+{} Mo), fuite probable", tr: "Bellek yalnızca büyüyor: {} → {} MB, {} dk içinde +{} MB, sızıntı gibi", tw: "記憶體只漲不跌：{} → {} MB，{} 分鐘內 +{} MB，疑似洩漏", uk: "Пам'ять тільки зростає: {} → {} МБ за {} хв (+{} МБ), схоже на витік", mb(self.from), mb(self.to), self.span_secs / 60, mb(self.grew()))
    }
}

#[derive(Default)]
pub struct Tracker {
    series: HashMap<(u32, u64), VecDeque<(u32, u64)>>, // (pid, start_time) -> (secs, commit bytes)
    last_sample: Option<u32>,
}

impl Tracker {
    /// Feed one refresh tick; returns flags by pid. Sampling and judging run
    /// at most once per `SAMPLE_EVERY_SECS`, however fast the refresh is, and
    /// dead processes (or a reused pid with a new start time) are dropped.
    pub fn observe(&mut self, secs: u32, procs: &[(u32, u64, u64)]) -> HashMap<u32, Flag> {
        if self.last_sample.is_some_and(|s| secs.saturating_sub(s) < SAMPLE_EVERY_SECS) {
            return self.flags();
        }
        self.last_sample = Some(secs);
        let alive: std::collections::HashSet<(u32, u64)> = procs.iter().map(|&(pid, start, _)| (pid, start)).collect();
        self.series.retain(|k, _| alive.contains(k));
        for &(pid, start, commit) in procs {
            if commit == 0 {
                continue; // unknown is not zero growth
            }
            let q = self.series.entry((pid, start)).or_default();
            q.push_back((secs, commit));
            while q.front().is_some_and(|&(t, _)| secs.saturating_sub(t) > WINDOW_SECS) {
                q.pop_front();
            }
        }
        self.flags()
    }

    fn flags(&self) -> HashMap<u32, Flag> {
        self.series.iter().filter_map(|(&(pid, _), q)| judge(q).map(|f| (pid, f))).collect()
    }
}

fn median3(v: &[u64]) -> u64 {
    let mut s: Vec<u64> = v.to_vec();
    s.sort_unstable();
    s[s.len() / 2]
}

/// The judgement, pure so the false-positive guards are testable.
pub fn judge(q: &VecDeque<(u32, u64)>) -> Option<Flag> {
    if q.len() < MIN_SAMPLES {
        return None;
    }
    let (t0, _) = *q.front()?;
    let (t1, _) = *q.back()?;
    let span = t1.saturating_sub(t0);
    if span < MIN_SPAN_SECS {
        return None;
    }
    let vals: Vec<u64> = q.iter().map(|&(_, v)| v).collect();
    let from = median3(&vals[..3]);
    let to = median3(&vals[vals.len() - 3..]);
    let grew = to.checked_sub(from)?;
    if grew < MIN_GROWTH || grew * 100 < from.saturating_mul(MIN_GROWTH_PCT) {
        return None;
    }
    // Mostly non-decreasing: a small dip (<=1% of the start) is allocator noise,
    // a real give-back step is not. At least 80% of steps must hold or grow.
    let dip = (from / 100).max(1 << 20);
    let steps = vals.len() - 1;
    let holding = vals.windows(2).filter(|w| w[1] + dip >= w[0]).count();
    if holding * 5 < steps * 4 {
        return None;
    }
    // Still near the peak at the end: memory already handed back is not a leak.
    let peak = *vals.iter().max()?;
    if to * 100 < peak * 95 {
        return None;
    }
    // The growth is spread over the window (regression slope), not one jump at
    // the start (cache warm-up) followed by a flat line.
    let (mt, mv) = (span as f64 / 2.0, vals.iter().sum::<u64>() as f64 / vals.len() as f64);
    let (mut num, mut den) = (0.0, 0.0);
    for &(t, v) in q {
        let dt = f64::from(t - t0) - mt;
        num += dt * (v as f64 - mv);
        den += dt * dt;
    }
    if den <= 0.0 || num / den < grew as f64 / f64::from(span) * 0.5 {
        return None;
    }
    Some(Flag { from, to, span_secs: span })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    fn series(vals: &[u64], step: u32) -> VecDeque<(u32, u64)> {
        vals.iter().enumerate().map(|(i, &v)| (i as u32 * step, v)).collect()
    }
    fn ramp(from: u64, to: u64, n: usize) -> Vec<u64> {
        (0..n).map(|i| from + (to - from) * i as u64 / (n - 1) as u64).collect()
    }

    #[test]
    fn steady_growth_over_ten_minutes_is_flagged_with_reason() {
        let f = judge(&series(&ramp(100 * MB, 220 * MB, 61), 10)).expect("flag");
        assert_eq!(f.span_secs, 600);
        assert_eq!(f.grew(), 116 * MB); // median of first/last three: 102 → 218 MiB, not the 100 → 220 ends
        assert!(f.reason().contains("116"), "median-based growth in reason: {}", f.reason());
    }

    #[test]
    fn short_small_or_relative_only_growth_is_not_flagged() {
        assert!(judge(&series(&ramp(100 * MB, 220 * MB, 30), 10)).is_none()); // span 290 s
        assert!(judge(&series(&ramp(100 * MB, 150 * MB, 61), 10)).is_none()); // +50 MiB < 64
        assert!(judge(&series(&ramp(2000 * MB, 2200 * MB, 61), 10)).is_none()); // +10% only
        assert!(judge(&series(&ramp(100 * MB, 220 * MB, 10), 70)).is_none()); // too few samples
    }

    #[test]
    fn warmup_jump_sawtooth_and_giveback_are_not_flagged() {
        let mut warm = vec![100 * MB; 61];
        for v in &mut warm[3..] {
            *v = 220 * MB; // one jump, then flat: slope guard
        }
        assert!(judge(&series(&warm, 10)).is_none());
        let saw: Vec<u64> = (0..61).map(|i| (100 + (i % 2) * 90 + i) as u64 * MB).collect();
        assert!(judge(&series(&saw, 10)).is_none()); // steps keep giving back
        let mut back = ramp(100 * MB, 260 * MB, 61);
        for v in &mut back[58..] {
            *v = 150 * MB; // handed back at the end
        }
        assert!(judge(&series(&back, 10)).is_none());
    }

    #[test]
    fn tracker_throttles_samples_and_drops_dead_or_reused_pids() {
        let mut tr = Tracker::default();
        for i in 0..61u32 {
            let mem = (100 + i * 2) as u64 * MB;
            let flags = tr.observe(i * 10, &[(7, 1, mem), (8, 1, 50 * MB)]);
            if i < 60 {
                assert!(flags.is_empty(), "no flag before the window is long enough");
            }
        }
        assert!(tr.observe(605, &[(7, 1, 999 * MB)]).contains_key(&7)); // throttled: judged on old samples
        assert_eq!(tr.series[&(7, 1)].len(), 61);
        let flags = tr.observe(610, &[(7, 2, 100 * MB)]); // pid reused, new start: old series gone
        assert!(flags.is_empty() && !tr.series.contains_key(&(7, 1)) && !tr.series.contains_key(&(8, 1)));
    }
}
