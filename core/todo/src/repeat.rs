//! Repeat rules: which days a bulk-added task lands on.
//!
//! Pure date math, shared by the app shells so macOS and linows expand the
//! same rule to the same days. The result is ordinary tasks, one per day, so
//! the stored task shape does not change.

use chrono::{Datelike, Days, NaiveDate};

/// Which days a repeated task takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Every day from the start.
    Daily,
    /// The weekdays set here, Monday first.
    Weekdays([bool; 7]),
    /// These days and no others.
    Dates(Vec<NaiveDate>),
}

/// The days a rule expands to, and what it had to leave out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Expansion {
    /// Sorted, without repeats.
    pub dates: Vec<NaiveDate>,
    /// An end date past the limit was cut back to it.
    pub clamped: bool,
    /// Listed dates left out: before `start`, or past the limit.
    pub dropped: usize,
}

/// Expands `rule` from `start` (inclusive).
///
/// The window is `limit_days` days counting `start` (at least one). Daily and
/// weekday rules run to `until`, or to the end of the window when `until` is
/// blank, and never past it. A date list takes the listed days inside the
/// window and ignores `until`.
pub fn expand(
    rule: &Rule,
    start: NaiveDate,
    until: Option<NaiveDate>,
    limit_days: u32,
) -> Expansion {
    let last = start
        .checked_add_days(Days::new(u64::from(limit_days.max(1)) - 1))
        .unwrap_or(start);
    match rule {
        Rule::Dates(listed) => {
            let mut dates: Vec<NaiveDate> = listed
                .iter()
                .copied()
                .filter(|d| (start..=last).contains(d))
                .collect();
            dates.sort();
            dates.dedup();
            let mut unique = listed.clone();
            unique.sort();
            unique.dedup();
            Expansion {
                dropped: unique.len() - dates.len(),
                dates,
                clamped: false,
            }
        }
        Rule::Daily | Rule::Weekdays(_) => {
            let clamped = until.is_some_and(|u| u > last);
            let end = until.map_or(last, |u| u.min(last));
            let mut dates = Vec::new();
            let mut day = start;
            while day <= end {
                let wanted = match rule {
                    Rule::Weekdays(set) => set[day.weekday().num_days_from_monday() as usize],
                    _ => true,
                };
                if wanted {
                    dates.push(day);
                }
                let Some(next) = day.succ_opt() else { break };
                day = next;
            }
            Expansion {
                dates,
                clamped,
                dropped: 0,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    #[test]
    fn daily_runs_to_the_end_date_inclusive() {
        let out = expand(&Rule::Daily, d(2026, 12, 14), Some(d(2026, 12, 17)), 30);
        assert_eq!(
            out.dates,
            vec![
                d(2026, 12, 14),
                d(2026, 12, 15),
                d(2026, 12, 16),
                d(2026, 12, 17)
            ]
        );
        assert!(!out.clamped);
    }

    #[test]
    fn a_blank_end_date_takes_the_whole_window() {
        let out = expand(&Rule::Daily, d(2026, 12, 14), None, 30);
        assert_eq!(out.dates.len(), 30);
        assert_eq!(out.dates.last(), Some(&d(2027, 1, 12)));
        assert!(!out.clamped);
    }

    #[test]
    fn an_end_date_past_the_limit_is_cut_back_and_flagged() {
        let out = expand(&Rule::Daily, d(2026, 12, 14), Some(d(2027, 6, 1)), 7);
        assert_eq!(out.dates.len(), 7);
        assert_eq!(out.dates.last(), Some(&d(2026, 12, 20)));
        assert!(out.clamped);
    }

    #[test]
    fn an_end_date_before_the_start_gives_nothing() {
        let out = expand(&Rule::Daily, d(2026, 12, 14), Some(d(2026, 12, 13)), 30);
        assert!(out.dates.is_empty());
    }

    #[test]
    fn weekdays_pick_only_the_set_days() {
        // Mon, Wed, Fri. 2026-12-14 is a Monday.
        let set = [true, false, true, false, true, false, false];
        let out = expand(
            &Rule::Weekdays(set),
            d(2026, 12, 14),
            Some(d(2026, 12, 27)),
            30,
        );
        assert_eq!(
            out.dates,
            vec![
                d(2026, 12, 14),
                d(2026, 12, 16),
                d(2026, 12, 18),
                d(2026, 12, 21),
                d(2026, 12, 23),
                d(2026, 12, 25)
            ]
        );
    }

    #[test]
    fn weekdays_with_none_set_give_nothing() {
        let out = expand(&Rule::Weekdays([false; 7]), d(2026, 12, 14), None, 30);
        assert!(out.dates.is_empty());
    }

    #[test]
    fn dates_are_sorted_deduplicated_and_kept_inside_the_window() {
        let rule = Rule::Dates(vec![
            d(2026, 12, 20),
            d(2026, 12, 16),
            d(2026, 12, 16),
            d(2026, 12, 10),
            d(2027, 3, 1),
        ]);
        let out = expand(&rule, d(2026, 12, 14), None, 30);
        assert_eq!(out.dates, vec![d(2026, 12, 16), d(2026, 12, 20)]);
        assert_eq!(out.dropped, 2);
    }

    #[test]
    fn the_window_crosses_month_and_year_ends() {
        let out = expand(&Rule::Daily, d(2026, 12, 30), Some(d(2027, 1, 2)), 30);
        assert_eq!(
            out.dates,
            vec![
                d(2026, 12, 30),
                d(2026, 12, 31),
                d(2027, 1, 1),
                d(2027, 1, 2)
            ]
        );
    }

    #[test]
    fn a_zero_limit_still_takes_the_start_day() {
        let out = expand(&Rule::Daily, d(2026, 12, 14), None, 0);
        assert_eq!(out.dates, vec![d(2026, 12, 14)]);
    }
}
