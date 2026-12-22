//! Time that goes backwards in a file: flagged, and the rows from there placed after the ones before, never silently
//! reordered. Shared by the CSV, Parquet, HDF5 and plugin readers, the binary readers (through `strided::Ordering`) and
//! the browser-only core, which includes this file as it is.
//!
//! A logger that restarts (a power cycle) starts its clock again: an uptime goes back to 0, a real-time clock that lost
//! its time reads 2000-01-01 until GPS sets it. Holding each such row at the latest time so far stacked every boot after
//! the first at one instant (stress `resets`, Dec 20: 86 to 98% of the rows). Instead, where a row reads earlier than
//! the latest time so far, the rows from it on are shifted on so they follow the ones before, one usual interval later,
//! keeping their own spacing. The shift ends at the first row whose own time is at or past the latest placed time (a
//! clock that was set again: the file's times carry on as they are). A single row out of place therefore lands one
//! interval after the row before it, and the next row is back on the file's own times.

use serde::{Deserialize, Serialize};

/// Time that goes backwards in a file: where, and how the rows from there were placed. The rows stay in file order; a
/// row that reads earlier than the latest time so far starts a run shifted to follow the ones before (see the module).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Backwards {
    /// How many rows read earlier than the latest time before them (each starts a shifted run).
    pub count: usize,
    /// The first few: (data row, the time reached so far, the time the row says), nanoseconds.
    pub first: Vec<(usize, i64, i64)>,
    /// Where the scan stands, between calls of [`clamp_backwards`].
    #[serde(skip)]
    scan: Scan,
}

/// The scan's state: the shift of the current run, the file's usual interval and the time the last row said.
#[derive(Clone, Copy, Debug, Default)]
struct Scan {
    shift: i64,
    step: i64,
    said: Option<i64>,
    /// The last row started a shifted run.
    restarted: bool,
}

impl PartialEq for Scan {
    /// A scan's state isn't part of what was found.
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Backwards {
    const KEPT: usize = 100;

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Notes one more place: the row that read earlier, the time reached so far and the time it said.
    pub fn record(&mut self, row: usize, reached: i64, said: i64) {
        self.count += 1;
        if self.first.len() < Self::KEPT {
            self.first.push((row, reached, said));
        }
    }

    /// Places a row that says `t` after `last`, the latest time placed so far (none before the first row), and returns
    /// its time; a row that reads earlier than `last` is recorded as data row `row`.
    pub fn place(&mut self, row: usize, t: i64, last: Option<i64>) -> i64 {
        let s = &mut self.scan;
        let said = s.said.replace(t);
        let after_restart = std::mem::take(&mut s.restarted);
        // the file's usual interval: from two rows in a run, not across a restart or a clock set again
        let learn = |s: &mut Scan| {
            if let Some(p) = said.filter(|&p| t > p && !after_restart) {
                s.step = t.saturating_sub(p);
            }
        };
        let Some(last) = last else { return t };
        if t >= last {
            // the file's own times carry on (a clock that was set again ends a shifted run)
            if s.shift == 0 {
                learn(s);
            }
            s.shift = 0;
            return t;
        }
        let shifted = t.saturating_add(s.shift);
        if shifted >= last {
            learn(s);
            return shifted;
        }
        // the time starts again: this row and the ones after follow the latest time, one usual interval on
        let at = last.saturating_add(s.step);
        s.shift = at.saturating_sub(t);
        s.restarted = true;
        self.record(row, last, t);
        at
    }

    /// The shift of the current run: what is added to the times the file says from the last row placed on.
    pub fn shift(&self) -> i64 {
        self.scan.shift
    }

    /// The note for the person: how many places, and the first (a CSV or Parquet file's rows).
    pub fn note(&self) -> Option<String> {
        self.note_of("row", "data row")
    }

    /// The same note for what a file calls its rows: `("record", "record")` for a binary file. `many` names them,
    /// `first_at` says where the first is.
    pub fn note_of(&self, many: &str, first_at: &str) -> Option<String> {
        let &(row, reached, said) = self.first.first()?;
        let s = |ns: i64| format!("{} s", ns as f64 / 1e9);
        Some(format!(
            "Time goes backwards in {} {many}{} (first at {first_at} {row}: it says {}, after {}). The time starts again there, as after a restart: from each such {many} on, the {many}s follow the ones before, keeping their own spacing, until the file's own time passes them again. The file isn't reordered.",
            self.count,
            if self.count == 1 { "" } else { "s" },
            s(said),
            s(reached)
        ))
    }
}

/// Places the times `t` of the rows from data row `first_row` (the header being row 1) in file order after `prev`, the
/// latest time placed so far, and leaves `prev` at the last: where a row reads earlier, it and the rows after it are
/// shifted to follow (see the module), and the place is recorded in `found`, which carries the scan between calls.
pub fn clamp_backwards(t: &mut [i64], prev: &mut Option<i64>, first_row: usize, found: &mut Backwards) {
    for (i, x) in t.iter_mut().enumerate() {
        *x = found.place(first_row + i, *x, *prev);
        *prev = Some(*x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(raw: &[i64]) -> (Vec<i64>, Backwards) {
        let mut t = raw.to_vec();
        let mut found = Backwards::default();
        clamp_backwards(&mut t, &mut None, 1, &mut found);
        (t, found)
    }

    #[test]
    fn times_in_order_are_left_as_they_are() {
        let (t, found) = placed(&[0, 10, 10, 20, 35]);
        assert_eq!(t, [0, 10, 10, 20, 35]);
        assert!(found.is_empty() && found.note().is_none());
    }

    #[test]
    fn an_uptime_that_starts_again_follows_the_boot_before() {
        // two boots of 4 rows at 10 ns, then a third shorter one
        let (t, found) = placed(&[0, 10, 20, 30, 0, 10, 20, 30, 0, 10]);
        assert_eq!(t, [0, 10, 20, 30, 40, 50, 60, 70, 80, 90]);
        assert_eq!(found.count, 2);
        assert_eq!(found.first, [(5, 30, 0), (9, 70, 0)]);
        let note = found.note().unwrap();
        assert!(
            note.starts_with("Time goes backwards in 2 rows (first at data row 5: it says 0 s, after 0.00000003 s).")
        );
    }

    #[test]
    fn a_clock_set_again_ends_the_shift() {
        // a real-time clock at 1000.. falls back to 0 after a restart, then is set to 2000 (the real time)
        let (t, found) = placed(&[1000, 1010, 1020, 0, 10, 20, 2000, 2010]);
        assert_eq!(t, [1000, 1010, 1020, 1030, 1040, 1050, 2000, 2010]);
        assert_eq!(found.count, 1);
    }

    #[test]
    fn a_single_row_out_of_place_lands_after_the_row_before_and_the_next_is_on_time() {
        let (t, found) = placed(&[0, 10, 20, 5, 30, 40]);
        assert_eq!(t, [0, 10, 20, 30, 30, 40]);
        assert_eq!(found.count, 1);
    }

    #[test]
    fn a_scan_carries_on_across_calls() {
        let (mut a, mut b) = (vec![0, 10, 20], vec![0, 10, 20]);
        let (mut prev, mut found) = (None, Backwards::default());
        clamp_backwards(&mut a, &mut prev, 1, &mut found);
        clamp_backwards(&mut b, &mut prev, 4, &mut found);
        assert_eq!(b, [30, 40, 50]);
        assert_eq!(found.first, [(4, 20, 0)]);
    }

    #[test]
    fn times_too_far_apart_to_subtract_stay_in_order() {
        // a damaged file (found by the Parquet fuzz target, CI Dec 22): the interval doesn't fit in 64 bits, and as a
        // wrapped, negative one it would place the restart at row 3 before the rows it follows
        let (t, found) = placed(&[-2, i64::MAX - 1, 0, 5]);
        assert!(t.is_sorted(), "{t:?}");
        assert_eq!((t[1], found.count), (i64::MAX - 1, 1));
    }

    #[test]
    fn the_scan_state_is_not_part_of_what_was_found() {
        let (_, found) = placed(&[0, 10, 0, 10]);
        let back: Backwards = serde_json::from_str(&serde_json::to_string(&found).unwrap()).unwrap();
        assert_eq!(back, found);
    }
}
