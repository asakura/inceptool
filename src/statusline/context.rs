//! # Context Window Estimate
//!
//! Derives how full the context window is and how many tokens are left.
//!
//! ## Edge Cases
//!
//! `used_percentage` is measured against the auto-compact window, which can be
//! smaller than `context_window_size`. Tokens left means left before that
//! window fills. When the token count does not match the percentage of the full
//! window, the smaller window is estimated from the two, which is approximate
//! because the percentage is rounded.

use inceptool_driver_claude::statusline::ContextWindow;

/// The percentage at which a window is full.
pub(super) const FULL_PCT: f64 = 100.0;
const DEFAULT_WINDOW_TOKENS: f64 = 200_000.0;
/// How far the computed and reported percentages may differ, both being
/// roundings of the same ratio.
const PCT_TOLERANCE: f64 = 1.0;

/// Returns the reported usage, or zero when there is none.
#[must_use = "returns the reported usage, clamped to 0..=100"]
pub(super) fn used_pct(window: ContextWindow) -> f64 {
    window
        .used_percentage
        .unwrap_or_default()
        .clamp(0.0, FULL_PCT)
}

/// Estimates the tokens left before the window fills.
#[expect(
    clippy::float_arithmetic,
    reason = "token counts are estimates derived from a percentage"
)]
#[must_use = "returns the tokens left before the window fills"]
pub(super) fn tokens_left(window: ContextWindow) -> f64 {
    let size = window.context_window_size.unwrap_or(DEFAULT_WINDOW_TOKENS);
    let pct = used_pct(window);
    let used = window.total_input_tokens.unwrap_or_default();

    if pct >= FULL_PCT {
        return 0.0;
    }

    if used <= 0.0_f64 {
        return (size * (FULL_PCT - pct) / FULL_PCT).floor();
    }

    let full_window_pct = used * FULL_PCT / size;
    let limit = if pct <= 0.0_f64 || (full_window_pct - pct).abs() <= PCT_TOLERANCE {
        size
    } else {
        (used * FULL_PCT / pct).min(size)
    };

    (limit - used).max(0.0).floor()
}
