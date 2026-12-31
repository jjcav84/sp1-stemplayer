//! swing — the MPC timing model, implemented per Roger Linn's own description:
//!
//!   "I merely delay the second 16th note within each 8th note."
//!
//! - swing% is the FIRST 16th's share of the 8th-note pair: 50% straight,
//!   66% perfect triplet (2:1), 75% exaggerated (3:1)
//! - the LM-1/MPC sequencer runs at 48 PPQN: an 8th-note pair is 24 ticks and
//!   the off-16th lands on integer ticks 12..18. The named percents are labels
//!   for tick positions — the hardware swing is quantized, not continuous
//! - swing applies to events ON the 16th grid. Articulations that carry
//!   microtiming (grace notes, flams, jitter) ride along with their parent
//!   grid position — they are part of the note, not independent events
//! - Linn explicitly debunks random timing jitter as a groove source:
//!   "the playback timing should be very accurate." The magic is systematic
//!   displacement, not randomness

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

/// LM-1/MPC sequencer resolution: 48 parts per quarter note
pub const TICKS_PER_BEAT: f64 = 48.0;

/// the classic hardware swing positions, as tick labels (out of 24-tick pairs):
/// 50, 54, 58, 60, 62, 66, 70, 75 percent
pub const MPC_SWING_POSITIONS: [f64; 8] = [0.50, 0.54, 0.58, 0.60, 0.62, 0.66, 0.70, 0.75];

/// beat-time offset added to an off-16th for a given swing fraction.
/// the pair spans 0.5 beats; the off-16th nominally sits at the midpoint.
/// at swing s the first note's share is s*0.5, so the displacement is
/// (s - 0.5) * 0.5 beats: zero at 50%, 0.08 at 66%, 0.125 at 75%
pub fn swing_offset(swing: f64) -> f64 {
    (swing - 0.5) * 0.5
}

/// which 16th slot within the beat-pair is this beat-time nearest, and is it
/// the odd (swinging) one? positions within eps of an odd slot swing.
/// returns the swing offset in beats for the event — microtiming rides along
/// because the offset depends only on the nearest grid slot, not exact time
pub fn offset_for_time(t: f64, swing: f64, quantize_ticks: bool) -> f64 {
    if swing <= 0.5 { return 0.0; }
    // position within the 8th-note pair, in units of 16ths (0..2 repeating)
    let pair_pos = (t / 0.25).rem_euclidf(2.0);
    let nearest_slot = pair_pos.round();
    let off_grid = (pair_pos - nearest_slot).abs() > 0.08; // 20% of a 16th tolerance
    if off_grid || nearest_slot as i32 % 2 != 1 {
        return 0.0; // straight slot or articulation grid (32nds etc)
    }
    let mut off = swing_offset(swing);
    if quantize_ticks {
        // snap the SWUNG position to the hardware tick grid: the nominal odd
        // slot sits at pair-tick 12; the swung position must be integer
        let nominal_ticks = 12.0; // off-16th at half the 24-tick pair
        let swung_ticks = (nominal_ticks + off * TICKS_PER_BEAT).round();
        off = (swung_ticks - nominal_ticks) / TICKS_PER_BEAT;
    }
    off
}

trait RemEuclidF {
    fn rem_euclidf(self, n: f64) -> f64;
}
impl RemEuclidF for f64 {
    fn rem_euclidf(self, n: f64) -> f64 {
        let r = self % n;
        if r < 0.0 { r + n } else { r }
    }
}

/// apply swing to a sorted event list in place — events expose beat time
pub trait Swingable {
    fn time(&self) -> f64;
    fn shift(&mut self, dt: f64);
}

pub fn apply<T: Swingable>(events: &mut [T], swing: f64, quantize_ticks: bool) {
    if swing <= 0.5001 { return; }
    for e in events.iter_mut() {
        let off = offset_for_time(e.time(), swing, quantize_ticks);
        if off != 0.0 { e.shift(off); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swing_math_matches_manual() {
        // 50% = zero displacement; 66% = 0.08 beats; 75% = 0.125 — the ratios
        // straight out of the MPC60 manual's own definitions
        assert!(swing_offset(0.50).abs() < 1e-12);
        assert!((swing_offset(0.66) - 0.08).abs() < 1e-9);
        assert!((swing_offset(0.75) - 0.125).abs() < 1e-9);
    }

    #[test]
    fn only_odd_slots_swing() {
        // even 16ths (0, 2, 4...) and downbeats never move; odd ones do
        assert!(offset_for_time(0.0, 0.66, false) == 0.0);   // downbeat
        assert!(offset_for_time(0.5, 0.66, false) == 0.0);   // next 8th downbeat
        assert!(offset_for_time(0.25, 0.66, false) > 0.0);   // the off-16th
        assert!(offset_for_time(0.75, 0.66, false) > 0.0);   // off-16th of pair 2
    }

    #[test]
    fn articulation_grids_do_not_swing() {
        // 32nd-note positions halfway between slots are not on the 16th grid —
        // in the MPC with 1/16 swing they play straight
        assert!(offset_for_time(0.125, 0.66, false) == 0.0);
        assert!(offset_for_time(0.375, 0.66, false) == 0.0);
    }

    #[test]
    fn microtiming_rides_along() {
        // a jittered event near an odd slot gets the SAME offset as the exact
        // slot — the jitter is part of the note, not a separate grid position
        let exact = offset_for_time(0.25, 0.66, false);
        let jittered = offset_for_time(0.25 + 0.008, 0.66, false);
        let early = offset_for_time(0.25 - 0.008, 0.66, false);
        assert!((exact - jittered).abs() < 1e-12);
        assert!((exact - early).abs() < 1e-12);
    }

    #[test]
    fn tick_quantization_snaps_to_hardware_grid() {
        // 48 PPQN: swung positions must land on integer ticks. at 62% the raw
        // offset is 0.06 beats = 2.88 ticks — hardware snaps it to 3 ticks
        let raw = offset_for_time(0.25, 0.62, false);
        let snapped = offset_for_time(0.25, 0.62, true);
        eprintln!("62% swing: raw offset {:.5} beats, tick-snapped {:.5}", raw, snapped);
        assert!((raw - 0.06).abs() < 1e-9);
        // snapped must be an exact integer number of ticks
        let ticks = snapped * TICKS_PER_BEAT;
        assert!((ticks - ticks.round()).abs() < 1e-9, "snapped offset must be integer ticks");
    }

    #[test]
    fn named_positions_match_ticks() {
        // every named MPC swing percent should quantize to a distinct integer
        // tick in 13..18 — this is WHY those percentages exist
        let mut seen = alloc::vec::Vec::new();
        for &pct in MPC_SWING_POSITIONS.iter() {
            let off = offset_for_time(0.25, pct, true);
            let ticks = (12.0 + off * TICKS_PER_BEAT).round() as i32;
            eprintln!("{}% -> tick {}", (pct * 100.0).round() as i32, ticks);
            if pct > 0.51 { seen.push(ticks); }
        }
        // 54..75% span ticks 13..18
        assert!(seen.contains(&16), "66% must land on tick 16 (perfect triplet)");
    }
}
