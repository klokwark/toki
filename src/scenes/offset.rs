//! Audio offset from play data: every finished run (not AUTO / bot / practice) leaves the
//! average timing of its smash presses; once enough presses agree, Settings → Gameplay offers
//! to fix the offset in one click, and a toast points there.

use crate::app::Ctx;
use crate::settings::Settings;

/// A run needs this many smash presses to count.
const MIN_RUN: usize = 5;
/// Presses across the kept runs before anything is suggested.
const MIN_TOTAL: u32 = 20;
/// Runs kept.
const KEEP: usize = 8;
/// Smaller errors aren't worth changing anything for (ms).
const THRESH_MS: f32 = 8.0;

/// Mean with the outer fifth on each side dropped (a stray mash shouldn't move the offset).
pub fn trimmed_mean(v: &[f32]) -> f32 {
    let mut s: Vec<f32> = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let cut = s.len() / 5;
    let mid = &s[cut..s.len() - cut];
    mid.iter().sum::<f32>() / mid.len().max(1) as f32
}

/// How many ms to add to the audio offset, if the data says so.
pub fn suggestion(s: &Settings) -> Option<f32> {
    let total: u32 = s.offset_runs.iter().map(|r| r.1).sum();
    if total < MIN_TOTAL {
        return None;
    }
    let mean = s.offset_runs.iter().map(|r| r.0 * r.1 as f32).sum::<f32>() / total as f32;
    (mean.abs() >= THRESH_MS).then_some(mean)
}

/// Note a finished run's smash timing (ms, + = late) and tell the player when it's off.
pub fn record_run(ctx: &mut Ctx, errs: &[f32]) {
    if errs.len() < MIN_RUN {
        return;
    }
    let before = suggestion(&ctx.settings);
    ctx.settings.offset_runs.push((trimmed_mean(errs), errs.len() as u32));
    let n = ctx.settings.offset_runs.len();
    if n > KEEP {
        ctx.settings.offset_runs.drain(..n - KEEP);
    }
    ctx.settings.save();
    if let Some(m) = suggestion(&ctx.settings) {
        // Only when it's new or moved noticeably, so it doesn't nag after every song.
        if before.map(|b| (b - m).abs() > 5.0).unwrap_or(true) {
            let side = if m > 0.0 { "late" } else { "early" };
            ctx.online.toast(format!("Your smashes land {:.0} ms {side} — fix it in Settings → Gameplay", m.abs()), true);
        }
    }
}

/// Apply the suggestion: shift the offset and start collecting afresh.
pub fn apply(ctx: &mut Ctx) -> Option<f32> {
    let m = suggestion(&ctx.settings)?;
    ctx.settings.audio_offset_ms = (ctx.settings.audio_offset_ms + m).round().clamp(-300.0, 300.0);
    ctx.settings.offset_runs.clear();
    ctx.settings.save();
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_only_with_enough_consistent_presses() {
        let mut s = Settings::default();
        assert_eq!(suggestion(&s), None);
        s.offset_runs = vec![(14.0, 8), (16.0, 6)];
        assert_eq!(suggestion(&s), None); // 14 presses: not enough yet
        s.offset_runs.push((15.0, 10));
        let m = suggestion(&s).unwrap();
        assert!((m - 14.96).abs() < 0.1, "{m}");
        s.offset_runs = vec![(3.0, 40)];
        assert_eq!(suggestion(&s), None); // too small to bother
        s.offset_runs = vec![(-20.0, 30)];
        assert_eq!(suggestion(&s), Some(-20.0));
    }

    #[test]
    fn trimmed_mean_ignores_strays() {
        let v = [10.0, 12.0, 11.0, 9.0, 13.0, 10.0, 11.0, 12.0, 120.0, -90.0];
        let m = trimmed_mean(&v);
        assert!((m - 11.0).abs() < 1.0, "{m}");
    }
}
