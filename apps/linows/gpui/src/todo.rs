//! The day planner's data, kept for the process: the tasks by day, the undo
//! and redo stacks and what Save last wrote, since the window is rebuilt on
//! every summon and an unsaved edit must not go with it. The rules are
//! macOS's: `todo_task_limit` unfinished tasks a day at most (three unless
//! the config says otherwise), three upcoming days, a three-day window in
//! which a late task can still be ticked. Nothing here saves by itself; the
//! panel writes the whole set back on Save.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use chrono::{Datelike, Local, NaiveDate};
use linows_backend::look_matching::normalize_for_search;
use linows_backend::look_todo::TodoTask;
use linows_backend::look_todo::repeat::{self, Rule};

pub const FUTURE_GROUP_LIMIT: usize = 3;
/// Days late an unfinished task stays completable before it locks.
pub const EXTENSION_WINDOW_DAYS: i64 = 3;
pub const TREND_DAYS: usize = 30;
pub const HEATMAP_WEEKS: usize = 52;
const UNDO_LIMIT: usize = 50;
/// Browsing shows this many past days; a search spans the retained year.
const BROWSE_PAST_DAYS: i64 = 31;
const NAME_MAX: usize = 256;
/// The store's day key, the one macOS writes.
const DAY_KEY: &str = "%Y-%m-%d";
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub done: bool,
    created_at: i64,
}

pub type Days = BTreeMap<NaiveDate, Vec<Task>>;

/// What a repeated add did, for the toast.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Repeated {
    pub added: usize,
    /// Days skipped because they held the cap of open tasks.
    pub full: usize,
    /// Days skipped because the task was already there.
    pub duplicate: usize,
    pub clamped: bool,
    pub dropped: usize,
}

impl Repeated {
    /// `Added 12 · skipped 2 (day full)`.
    pub fn summary(&self, reach: usize) -> String {
        let mut text = if self.added == 0 {
            "Nothing added".to_string()
        } else {
            format!("Added {}", self.added)
        };
        let reasons: Vec<(usize, &str)> =
            [(self.full, "day full"), (self.duplicate, "already there")]
                .into_iter()
                .filter(|(n, _)| *n > 0)
                .collect();
        let skipped: usize = reasons.iter().map(|(n, _)| n).sum();
        match reasons.as_slice() {
            [] => {}
            [(_, why)] => text.push_str(&format!(" \u{b7} skipped {skipped} ({why})")),
            many => {
                let each: Vec<String> = many.iter().map(|(n, why)| format!("{n} {why}")).collect();
                text.push_str(&format!(" \u{b7} skipped {skipped} ({})", each.join(", ")));
            }
        }
        if self.dropped > 0 {
            text.push_str(&format!(" \u{b7} {} out of range", self.dropped));
        }
        if self.clamped {
            text.push_str(&format!(" \u{b7} capped at {reach} days"));
        }
        text
    }
}

/// A day as typed into the repeat box: `2027-03-01`, `3/1`, `3/1/2027`,
/// `Mar 1` or `+14` (days after `base`). A month and day with no year mean
/// the next such day from `base`.
pub fn parse_day(text: &str, base: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('+') {
        let days: u64 = rest.trim().parse().ok()?;
        return base.checked_add_days(chrono::Days::new(days));
    }
    if let Ok(day) = NaiveDate::parse_from_str(text, DAY_KEY) {
        return Some(day);
    }
    let next_from = |month: u32, day: u32| {
        let this = NaiveDate::from_ymd_opt(base.year(), month, day)?;
        if this >= base {
            Some(this)
        } else {
            NaiveDate::from_ymd_opt(base.year() + 1, month, day)
        }
    };
    if text.contains('/') {
        let mut parts = text.split('/').map(|p| p.trim().parse::<u32>());
        let month = parts.next()?.ok()?;
        let day = parts.next()?.ok()?;
        return match parts.next() {
            None => next_from(month, day),
            Some(year) => NaiveDate::from_ymd_opt(year.ok()? as i32, month, day),
        };
    }
    let (name, day) = text.split_once(char::is_whitespace)?;
    let name = name.trim_end_matches('.').to_lowercase();
    let month = MONTHS
        .iter()
        .position(|m| name.len() >= 3 && m.to_lowercase().starts_with(&name[..3]))?;
    next_from(month as u32 + 1, day.trim().parse().ok()?)
}

/// The end of a repeat as typed: a day as `parse_day` reads it, or a bare
/// number of days counting `base`, so `5` ends four days after it.
pub fn parse_until(text: &str, base: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim();
    if text.starts_with('+') {
        return parse_day(text, base);
    }
    match text.parse::<u64>() {
        Ok(0) => None,
        Ok(count) => base.checked_add_days(chrono::Days::new(count - 1)),
        Err(_) => parse_day(text, base),
    }
}

/// The end of a weekday repeat typed as a number of weeks counting from
/// `base`: `4` ends 27 days after it. More than a hundred weeks is cut to a
/// hundred; the repeat limit caps it further.
pub fn parse_weeks(text: &str, base: NaiveDate) -> Option<NaiveDate> {
    let weeks: u64 = text.trim().parse().ok().filter(|w| *w > 0)?;
    base.checked_add_days(chrono::Days::new(weeks.min(100) * 7 - 1))
}

/// A comma-separated list of days; None when any of them cannot be read.
pub fn parse_days(text: &str, base: NaiveDate) -> Option<Vec<NaiveDate>> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| parse_day(part, base))
        .collect()
}

#[derive(Default)]
pub struct Today {
    pub done: usize,
    pub total: usize,
    pub open: Vec<String>,
}

impl Today {
    pub fn of(tasks: Vec<TodoTask>) -> Self {
        let day = Local::now().format(DAY_KEY).to_string();
        let mine: Vec<_> = tasks.into_iter().filter(|t| t.due_date == day).collect();
        Self {
            done: mine.iter().filter(|t| t.done).count(),
            total: mine.len(),
            open: mine
                .into_iter()
                .filter(|t| !t.done)
                .map(|t| t.name)
                .collect(),
        }
    }
}

#[derive(Clone)]
struct Snapshot {
    days: Days,
    revision: u64,
}

pub struct Todo {
    days: Days,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    revision: u64,
    next_revision: u64,
    saved_revision: u64,
    pub loaded: bool,
}

static STATE: Mutex<Todo> = Mutex::new(Todo {
    days: BTreeMap::new(),
    undo: Vec::new(),
    redo: Vec::new(),
    revision: 0,
    next_revision: 0,
    saved_revision: 0,
    loaded: false,
});

pub fn lock() -> MutexGuard<'static, Todo> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Unfinished tasks a day takes, from the config file.
pub fn unfinished_limit() -> usize {
    linows_backend::config::todo_task_limit()
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// `date` relative to today: 0 today, positive ahead, negative behind.
pub fn day_diff(date: NaiveDate) -> i64 {
    (date - today()).num_days()
}

/// Today, Tomorrow, Yesterday, In N days up to a week out; nothing further.
pub fn relative_phrase(diff: i64) -> Option<String> {
    match diff {
        0 => Some("Today".into()),
        1 => Some("Tomorrow".into()),
        -1 => Some("Yesterday".into()),
        2..=6 => Some(format!("In {diff} days")),
        _ => None,
    }
}

pub fn weekday(date: NaiveDate) -> &'static str {
    WEEKDAYS[date.weekday().num_days_from_sunday() as usize]
}

/// `Oct 6`.
pub fn month_day(date: NaiveDate) -> String {
    format!("{} {}", MONTHS[date.month0() as usize], date.day())
}

fn now_unix_s() -> i64 {
    Local::now().timestamp()
}

/// The search's folding: case and diacritics dropped, whitespace too.
pub fn fold_query(text: &str) -> String {
    normalize_for_search(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// A folded `needle` as a subsequence of `target`: `jul3` finds Jul 3,
/// `di` finds `đi`.
pub fn subsequence_match(needle: &str, target: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let mut wanted = needle.chars();
    let mut next = wanted.next();
    for ch in normalize_for_search(target).chars() {
        if Some(ch) == next {
            next = wanted.next();
            if next.is_none() {
                return true;
            }
        }
    }
    false
}

/// What a day card's title says, for the search to match on.
pub fn date_search_text(date: NaiveDate, diff: i64) -> String {
    format!(
        "{} {} {}",
        weekday(date),
        month_day(date),
        relative_phrase(diff).unwrap_or_default()
    )
}

/// Done and total per day.
pub type Counts = BTreeMap<NaiveDate, (usize, usize)>;

pub enum Period {
    Week,
    Month,
}

impl Todo {
    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn days(&self) -> &Days {
        &self.days
    }

    /// The store's rows, unless edits are waiting on Save: a read that
    /// answers late must not clobber them.
    pub fn replace(&mut self, rows: Vec<TodoTask>) {
        if self.is_dirty() {
            return;
        }
        self.days = BTreeMap::new();
        for row in rows {
            let Some(day) = NaiveDate::parse_from_str(&row.due_date, DAY_KEY).ok() else {
                continue;
            };
            self.days.entry(day).or_default().push(Task {
                id: row.id,
                name: row.name,
                done: row.done,
                created_at: row.created_at_unix_s,
            });
        }
        self.loaded = true;
        self.undo.clear();
        self.redo.clear();
        self.next_revision += 1;
        self.revision = self.next_revision;
        self.saved_revision = self.revision;
        self.ensure_today();
    }

    /// Everything, in the store's shape, with the revision it stands for.
    pub fn for_save(&self) -> (Vec<TodoTask>, u64) {
        let tasks = self
            .days
            .iter()
            .flat_map(|(day, list)| {
                let due = day.format(DAY_KEY).to_string();
                list.iter().map(move |t| TodoTask {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    done: t.done,
                    due_date: due.clone(),
                    created_at_unix_s: t.created_at,
                })
            })
            .collect();
        (tasks, self.revision)
    }

    /// A save landed: history survives it, so undoing back past the saved
    /// point relights Save by itself.
    pub fn mark_saved(&mut self, revision: u64) {
        self.saved_revision = revision;
    }

    pub fn ensure_today(&mut self) {
        self.days.entry(today()).or_default();
    }

    /// `affects_save` false for an empty date placeholder: undoable, but no
    /// revision bump.
    fn remember(&mut self, affects_save: bool) {
        self.redo.clear();
        self.undo.push(Snapshot {
            days: self.days.clone(),
            revision: self.revision,
        });
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        if affects_save {
            self.next_revision += 1;
            self.revision = self.next_revision;
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        let current = Snapshot {
            days: std::mem::replace(&mut self.days, snapshot.days),
            revision: self.revision,
        };
        self.redo.push(current);
        self.revision = snapshot.revision;
        self.ensure_today();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        let current = Snapshot {
            days: std::mem::replace(&mut self.days, snapshot.days),
            revision: self.revision,
        };
        self.undo.push(current);
        self.revision = snapshot.revision;
        self.ensure_today();
        true
    }

    pub fn open_count(&self, day: NaiveDate) -> usize {
        self.days
            .get(&day)
            .map_or(0, |list| list.iter().filter(|t| !t.done).count())
    }

    /// True when the task went in; a blank name or a day with `limit` open
    /// tasks refuses.
    pub fn add_task(&mut self, day: NaiveDate, raw: &str, limit: usize) -> bool {
        let name: String = raw.trim().chars().take(NAME_MAX).collect();
        if name.is_empty() || self.open_count(day) >= limit {
            return false;
        }
        self.remember(true);
        self.days.entry(day).or_default().push(Task {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            done: false,
            created_at: now_unix_s(),
        });
        true
    }

    /// A task added to every day `rule` reaches from `start`, as one undo step.
    /// A day with `limit` open tasks or the same name already is skipped, not
    /// failed. None for a blank name.
    pub fn add_repeated(
        &mut self,
        start: NaiveDate,
        raw: &str,
        rule: &Rule,
        until: Option<NaiveDate>,
        reach: usize,
        limit: usize,
    ) -> Option<Repeated> {
        let name: String = raw.trim().chars().take(NAME_MAX).collect();
        if name.is_empty() {
            return None;
        }
        let plan = repeat::expand(rule, start, until, reach as u32);
        let mut outcome = Repeated {
            clamped: plan.clamped,
            dropped: plan.dropped,
            ..Repeated::default()
        };
        let key = name.to_lowercase();
        let mut takers = Vec::new();
        for day in plan.dates.into_iter().filter(|d| *d >= today()) {
            let same = self
                .days
                .get(&day)
                .is_some_and(|list| list.iter().any(|t| t.name.to_lowercase() == key));
            if same {
                outcome.duplicate += 1;
            } else if self.open_count(day) >= limit {
                outcome.full += 1;
            } else {
                takers.push(day);
            }
        }
        if takers.is_empty() {
            return Some(outcome);
        }
        self.remember(true);
        let created_at = now_unix_s();
        outcome.added = takers.len();
        for day in takers {
            self.days.entry(day).or_default().push(Task {
                id: uuid::Uuid::new_v4().to_string(),
                name: name.clone(),
                done: false,
                created_at,
            });
        }
        Some(outcome)
    }

    /// Ticked or unticked, unless the day is past the extension window.
    pub fn toggle(&mut self, day: NaiveDate, id: &str) {
        if -day_diff(day) > EXTENSION_WINDOW_DAYS {
            return;
        }
        let Some(index) = self.index_of(day, id) else {
            return;
        };
        self.remember(true);
        let task = &mut self.days.get_mut(&day).expect("day exists")[index];
        task.done = !task.done;
    }

    pub fn rename(&mut self, day: NaiveDate, id: &str, raw: &str) {
        let name: String = raw.trim().chars().take(NAME_MAX).collect();
        let Some(index) = self.index_of(day, id) else {
            return;
        };
        if name.is_empty() || self.days[&day][index].name == name {
            return;
        }
        self.remember(true);
        self.days.get_mut(&day).expect("day exists")[index].name = name;
    }

    pub fn remove(&mut self, day: NaiveDate, id: &str) {
        let Some(index) = self.index_of(day, id) else {
            return;
        };
        self.remember(true);
        let list = self.days.get_mut(&day).expect("day exists");
        list.remove(index);
        // A past day emptied out has no add row, so the dead card goes.
        if list.is_empty() && day < today() {
            self.days.remove(&day);
        }
    }

    pub fn complete_all(&mut self, day: NaiveDate) {
        if self.open_count(day) == 0 {
            return;
        }
        self.remember(true);
        for task in self.days.get_mut(&day).expect("day exists") {
            task.done = true;
        }
    }

    pub fn clear_all(&mut self, day: NaiveDate) {
        if self.days.get(&day).is_none_or(|list| list.is_empty()) {
            return;
        }
        self.remember(true);
        self.days.insert(day, Vec::new());
    }

    fn index_of(&self, day: NaiveDate, id: &str) -> Option<usize> {
        self.days.get(&day)?.iter().position(|t| t.id == id)
    }

    pub fn future_count(&self) -> usize {
        let today = today();
        self.days.keys().filter(|day| **day > today).count()
    }

    /// The next free upcoming day, tomorrow first; none once three are up.
    pub fn add_date(&mut self) -> Option<NaiveDate> {
        if self.future_count() >= FUTURE_GROUP_LIMIT {
            return None;
        }
        let mut day = today().succ_opt()?;
        while self.days.contains_key(&day) {
            day = day.succ_opt()?;
        }
        self.remember(false);
        self.days.insert(day, Vec::new());
        Some(day)
    }

    /// Done and total for today.
    pub fn today_counts(&self) -> (usize, usize) {
        let list = self.days.get(&today());
        (
            list.map_or(0, |l| l.iter().filter(|t| t.done).count()),
            list.map_or(0, Vec::len),
        )
    }

    /// The cards to show, newest first, with their rows filtered by the
    /// folded `needle`, and how many older days browsing left out.
    pub fn visible(&self, needle: &str) -> (Vec<(NaiveDate, Vec<Task>)>, usize) {
        let searching = !needle.is_empty();
        let mut hidden_older = 0;
        let mut cards = Vec::new();
        for (day, list) in self.days.iter().rev() {
            let diff = day_diff(*day);
            if !searching && diff < -BROWSE_PAST_DAYS {
                hidden_older += 1;
                continue;
            }
            let rows: Vec<Task> =
                if searching && !subsequence_match(needle, &date_search_text(*day, diff)) {
                    let rows: Vec<Task> = list
                        .iter()
                        .filter(|t| subsequence_match(needle, &t.name))
                        .cloned()
                        .collect();
                    if rows.is_empty() {
                        continue;
                    }
                    rows
                } else {
                    list.clone()
                };
            cards.push((*day, rows));
        }
        (cards, hidden_older)
    }

    // --- Analytics, the macOS TodoAnalytics math -------------------------------

    pub fn counts(&self) -> Counts {
        self.days
            .iter()
            .map(|(day, list)| (*day, (list.iter().filter(|t| t.done).count(), list.len())))
            .collect()
    }
}

/// Done and total over the current Sunday-based week or calendar month.
pub fn period_stat(counts: &Counts, period: Period) -> (usize, usize) {
    let today = today();
    let week_start = today - chrono::Days::new(today.weekday().num_days_from_sunday() as u64);
    let week_end = week_start + chrono::Days::new(6);
    counts
        .iter()
        .filter(|(day, _)| match period {
            Period::Week => **day >= week_start && **day <= week_end,
            Period::Month => day.year() == today.year() && day.month() == today.month(),
        })
        .fold((0, 0), |(d, t), (_, (done, total))| (d + done, t + total))
}

/// Consecutive days with a completed task, counting back from today. A
/// blank today does not break the streak, it just does not extend it.
pub fn streak_days(counts: &Counts) -> usize {
    let done_on = |day: NaiveDate| counts.get(&day).is_some_and(|(done, _)| *done > 0);
    let today = today();
    let mut streak = usize::from(done_on(today));
    let mut cursor = today;
    while let Some(previous) = cursor.pred_opt()
        && done_on(previous)
    {
        streak += 1;
        cursor = previous;
    }
    streak
}

/// Completed tasks per day over the trailing month, oldest first.
pub fn trend(counts: &Counts) -> Vec<usize> {
    let today = today();
    (0..TREND_DAYS)
        .rev()
        .map(|back| {
            let day = today - chrono::Days::new(back as u64);
            counts.get(&day).map_or(0, |(done, _)| *done)
        })
        .collect()
}

/// The heatmap's intensity step for a day's done count: 0, 1, 2 and 3 or
/// more land on steps 0, 1, 3 and 4 of a five-step ramp.
pub fn heat_level(done: usize) -> usize {
    match done {
        0 => 0,
        1 => 1,
        2 => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Todo {
        Todo {
            days: BTreeMap::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            next_revision: 0,
            saved_revision: 0,
            loaded: true,
        }
    }

    #[test]
    fn phrases_cover_a_week_ahead() {
        assert_eq!(relative_phrase(0).as_deref(), Some("Today"));
        assert_eq!(relative_phrase(1).as_deref(), Some("Tomorrow"));
        assert_eq!(relative_phrase(-1).as_deref(), Some("Yesterday"));
        assert_eq!(relative_phrase(6).as_deref(), Some("In 6 days"));
        assert_eq!(relative_phrase(7), None);
        assert_eq!(relative_phrase(-2), None);
    }

    #[test]
    fn the_search_folds_case_marks_and_spaces() {
        assert!(subsequence_match(
            &fold_query("Jul 3"),
            "Tue Jul 3 Tomorrow"
        ));
        assert!(subsequence_match(&fold_query("di"), "đi chợ"));
        assert!(!subsequence_match(&fold_query("xyz"), "đi chợ"));
    }

    #[test]
    fn a_day_takes_the_limit_in_open_tasks() {
        let mut todo = fresh();
        let day = today();
        assert!(todo.add_task(day, "a", 3));
        assert!(todo.add_task(day, "b", 3));
        assert!(todo.add_task(day, "c", 3));
        assert!(!todo.add_task(day, "d", 3));
        assert!(todo.add_task(day, "d", 4));
        todo.undo();
        assert!(!todo.add_task(day, "   ", 3));
        let id = todo.days()[&day][0].id.clone();
        todo.toggle(day, &id);
        assert!(todo.add_task(day, "d", 3));
        assert_eq!(todo.today_counts(), (1, 4));
    }

    #[test]
    fn undo_and_redo_walk_the_history_and_the_dirty_flag() {
        let mut todo = fresh();
        let day = today();
        todo.add_task(day, "a", 3);
        assert!(todo.is_dirty());
        let (_, revision) = todo.for_save();
        todo.mark_saved(revision);
        assert!(!todo.is_dirty());
        todo.add_task(day, "b", 3);
        assert!(todo.is_dirty());
        assert!(todo.undo());
        assert!(!todo.is_dirty());
        assert_eq!(todo.days()[&day].len(), 1);
        assert!(todo.redo());
        assert_eq!(todo.days()[&day].len(), 2);
        assert!(todo.is_dirty());
    }

    #[test]
    fn upcoming_days_stop_at_three() {
        let mut todo = fresh();
        assert!(todo.add_date().is_some());
        assert!(todo.add_date().is_some());
        assert!(todo.add_date().is_some());
        assert!(todo.add_date().is_none());
        assert_eq!(todo.future_count(), 3);
        // Placeholders do not light Save.
        assert!(!todo.is_dirty());
    }

    #[test]
    fn a_streak_counts_back_from_today() {
        let today = today();
        let mut counts = Counts::new();
        counts.insert(today - chrono::Days::new(1), (1, 2));
        counts.insert(today - chrono::Days::new(2), (2, 2));
        assert_eq!(streak_days(&counts), 2);
        counts.insert(today, (1, 1));
        assert_eq!(streak_days(&counts), 3);
        counts.insert(today - chrono::Days::new(1), (0, 2));
        assert_eq!(streak_days(&counts), 1);
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
    }

    #[test]
    fn a_repeat_adds_one_task_per_day_as_one_undo_step() {
        let mut todo = fresh();
        let start = today();
        let out = todo
            .add_repeated(start, "Study English", &Rule::Daily, None, 5, 3)
            .expect("named");
        assert_eq!(out.added, 5);
        assert_eq!(todo.days().values().map(Vec::len).sum::<usize>(), 5);
        assert!(todo.undo());
        assert_eq!(todo.days().values().map(Vec::len).sum::<usize>(), 0);
    }

    #[test]
    fn a_full_day_and_a_repeat_of_the_same_name_are_skipped() {
        let mut todo = fresh();
        let start = today();
        let tomorrow = start.succ_opt().expect("tomorrow");
        for n in ["a", "b", "c"] {
            assert!(todo.add_task(start, n, 3));
        }
        assert!(todo.add_task(tomorrow, "gym", 3));
        let out = todo
            .add_repeated(start, "gym", &Rule::Daily, None, 3, 3)
            .expect("named");
        assert_eq!(out.full, 1);
        assert_eq!(out.duplicate, 1);
        assert_eq!(out.added, 1);
        assert_eq!(
            out.summary(3),
            "Added 1 \u{b7} skipped 2 (1 day full, 1 already there)"
        );
    }

    #[test]
    fn a_blank_name_adds_nothing_and_leaves_no_undo_step() {
        let mut todo = fresh();
        assert!(
            todo.add_repeated(today(), "  ", &Rule::Daily, None, 5, 3)
                .is_none()
        );
        assert!(!todo.undo());
    }

    #[test]
    fn the_summary_names_a_single_reason_and_a_cut_end_date() {
        let out = Repeated {
            added: 12,
            full: 2,
            clamped: true,
            ..Repeated::default()
        };
        assert_eq!(
            out.summary(30),
            "Added 12 \u{b7} skipped 2 (day full) \u{b7} capped at 30 days"
        );
        assert_eq!(Repeated::default().summary(30), "Nothing added");
    }

    #[test]
    fn typed_days_are_read_in_the_forms_the_box_names() {
        let base = day(2026, 12, 14);
        assert_eq!(parse_day("2027-03-01", base), Some(day(2027, 3, 1)));
        assert_eq!(parse_day("3/1", base), Some(day(2027, 3, 1)));
        assert_eq!(parse_day("12/20", base), Some(day(2026, 12, 20)));
        assert_eq!(parse_day("3/1/2028", base), Some(day(2028, 3, 1)));
        assert_eq!(parse_day("Mar 1", base), Some(day(2027, 3, 1)));
        assert_eq!(parse_day("jan 14", base), Some(day(2027, 1, 14)));
        assert_eq!(parse_day("+14", base), Some(day(2026, 12, 28)));
        assert_eq!(parse_day("soon", base), None);
        assert_eq!(parse_day("2/30", base), None);
    }

    #[test]
    fn a_day_list_needs_every_entry_readable() {
        let base = day(2026, 12, 14);
        assert_eq!(
            parse_days("12/16, 12/20", base),
            Some(vec![day(2026, 12, 16), day(2026, 12, 20)])
        );
        assert_eq!(parse_days("12/16, nope", base), None);
        assert_eq!(parse_days("", base), Some(Vec::new()));
    }

    #[test]
    fn a_bare_number_ends_the_repeat_after_that_many_days() {
        let base = day(2026, 12, 14);
        assert_eq!(parse_until("5", base), Some(day(2026, 12, 18)));
        assert_eq!(parse_until("1", base), Some(base));
        assert_eq!(parse_until("0", base), None);
        assert_eq!(parse_until("3/1", base), Some(day(2027, 3, 1)));
        assert_eq!(parse_until("+5", base), Some(day(2026, 12, 19)));
    }

    #[test]
    fn complete_all_and_clear_all_work_on_days_a_repeat_made() {
        let mut todo = fresh();
        let start = today();
        todo.add_repeated(start, "Study", &Rule::Daily, None, 5, 3);
        let ahead = start.checked_add_days(chrono::Days::new(2)).expect("day");
        todo.complete_all(ahead);
        assert!(todo.days()[&ahead].iter().all(|t| t.done));
        todo.clear_all(ahead);
        assert!(todo.days()[&ahead].is_empty());
    }

    #[test]
    fn weeks_end_on_the_last_day_of_the_last_week() {
        let base = day(2026, 12, 14);
        assert_eq!(parse_weeks("1", base), Some(day(2026, 12, 20)));
        assert_eq!(parse_weeks("4", base), Some(day(2027, 1, 10)));
        assert_eq!(parse_weeks("0", base), None);
        assert_eq!(parse_weeks("many", base), None);
        assert_eq!(parse_weeks("99999999999", base), parse_weeks("100", base));
    }
}
