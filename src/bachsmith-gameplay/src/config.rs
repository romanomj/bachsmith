//! Forgiving timing configuration and hit-tier definitions for `bachsmith-gameplay`.

use serde::{Deserialize, Serialize};

/// Forgiving timing windows and scoring parameters (physical wall-clock milliseconds/seconds).
///
/// All windows are evaluated in physical wall-clock time so slow-down practice (`0.5x..=1.0x`)
/// preserves identical timing feel for the drummer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TimingConfig {
    /// `|error_ms| <= perfect_ms` -> `HitTier::Perfect` (100 pts). Default: `75.0 ms`.
    pub perfect_ms: f64,
    /// `|error_ms| <= great_ms` -> `HitTier::Great` (75 pts). Default: `150.0 ms`.
    pub great_ms: f64,
    /// `|error_ms| <= good_ms` -> `HitTier::Good` (50 pts). Default: `225.0 ms`.
    pub good_ms: f64,
    /// `|error_ms| <= ok_ms` -> `HitTier::Ok` (25 pts). Default: `300.0 ms`.
    pub ok_ms: f64,
    /// Early acceptance cutoff (default `300.0 ms == ok_ms` -> asymmetric `[-300 ms, +750 ms]`
    /// window so stick bounce/flam never steals an upcoming note as a 0-pt Save; configurable).
    pub early_save_ms: f64,
    /// Late rescue cutoff (`+750.0 ms` -> 0 pts, no crash; miss beyond this).
    pub late_save_ms: f64,
    /// Wall-clock time an alien spends descending from spawn line to optimal impact line.
    /// Default: `1.0 s` (configurable `0.6..=2.0 s`).
    pub lookahead_s: f64,
    /// Extra wall-clock grace after a roll's `duration_s` for trailing buzz hits.
    /// Default: `0.150 s`.
    pub roll_tail_grace_s: f64,
    /// Bonus points awarded per rapid-fire hit during an active roll. Default: `5`.
    pub roll_pulse_points: u32,
    /// Maximum cumulative bonus points per roll note. Default: `50`.
    pub roll_bonus_cap: u32,
}

impl Default for TimingConfig {
    fn default() -> Self {
        Self {
            perfect_ms: 75.0,
            great_ms: 150.0,
            good_ms: 225.0,
            ok_ms: 300.0,
            early_save_ms: 300.0,
            late_save_ms: 750.0,
            lookahead_s: 1.0,
            roll_tail_grace_s: 0.150,
            roll_pulse_points: 5,
            roll_bonus_cap: 50,
        }
    }
}

impl TimingConfig {
    /// Classify a signed physical wall-clock timing error (negative = early, positive = late)
    /// into a `HitTier`, returning `None` if outside `[-early_save_ms, +late_save_ms]`.
    #[inline]
    pub fn classify(&self, error_ms: f64) -> Option<HitTier> {
        if !error_ms.is_finite() || error_ms < -self.early_save_ms || error_ms > self.late_save_ms {
            return None;
        }
        let abs_err = error_ms.abs();
        if abs_err <= self.perfect_ms {
            Some(HitTier::Perfect)
        } else if abs_err <= self.great_ms {
            Some(HitTier::Great)
        } else if abs_err <= self.good_ms {
            Some(HitTier::Good)
        } else if abs_err <= self.ok_ms {
            Some(HitTier::Ok)
        } else {
            Some(HitTier::Save)
        }
    }
}

/// Graded hit quality tier. Players can never fail; tiers measure progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HitTier {
    /// `|error_ms| <= 75.0` (100 pts)
    Perfect,
    /// `|error_ms| <= 150.0` (75 pts)
    Great,
    /// `|error_ms| <= 225.0` (50 pts)
    Good,
    /// `|error_ms| <= 300.0` (25 pts)
    Ok,
    /// Default asymmetric window: `+300.0 < error_ms <= +750.0` ms late
    /// (and `-early_save_ms <= error_ms < -300.0` only if `early_save_ms > ok_ms`).
    /// 0 pts, alien cleared, zero crash damage.
    Save,
}

impl HitTier {
    /// Base points awarded for hitting a note at this tier.
    #[inline]
    pub const fn points(self) -> u32 {
        match self {
            HitTier::Perfect => 100,
            HitTier::Great => 75,
            HitTier::Good => 50,
            HitTier::Ok => 25,
            HitTier::Save => 0,
        }
    }

    /// True for scored tiers (`Perfect`, `Great`, `Good`, `Ok`); false for `Save`.
    #[inline]
    pub const fn is_scored(self) -> bool {
        !matches!(self, HitTier::Save)
    }
}
