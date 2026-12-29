//! List rows and timeline lanes: building the Slint `CommuteRow`/`StopLane`
//! models, synchronously from the process-global arrivals feed (`feed.rs`) —
//! no network on the UI thread. Before the feed has anything cached a row
//! simply renders its lanes without arrival tags, so there is no separate
//! "skeleton" pass.

use std::path::Path;

use slint::{ModelRc, SharedString, VecModel};
use time::OffsetDateTime;

use sgbr_core::commute::display::{format_next_time, format_timeline_labels};
use sgbr_core::commute::model::Commute;
use sgbr_core::commute::schedule::active_stop_plans;
use sgbr_core::commute::store::CommuteStore;
use sgbr_core::lta::arrival::StopArrivals;

use crate::feed::feed;
use crate::{AppWindow, ArrivalTag, CommuteRow, StopLane, load_key, now_sgt};

/// The 7 weekday flags (Mon..Sun) of a commute's active days, for the day pills.
fn day_flags(commute: &Commute) -> Vec<bool> {
    use time::Weekday::{Friday, Monday, Saturday, Sunday, Thursday, Tuesday, Wednesday};
    [
        Monday, Tuesday, Wednesday, Thursday, Friday, Saturday, Sunday,
    ]
    .iter()
    .map(|d| commute.days.contains(*d))
    .collect()
}

/// `next <Day> HH:MM` for an inactive card, or empty if there is no next window.
fn next_time_line(commute: &Commute, now: OffsetDateTime) -> String {
    commute
        .next_window_start(now)
        .map_or_default(format_next_time)
}

/// "N stops · M buses" for an inactive card.
fn counts_line(commute: &Commute) -> String {
    let stops = commute.stops.len();
    let buses: usize = commute.stops.iter().map(|s| s.buses.len()).sum();
    format!("{stops} stops · {buses} buses")
}

/// One active commute's stop lanes, from the feed's latest responses.
fn commute_stop_arrivals(commute: &Commute, now: OffsetDateTime) -> Vec<StopArrivals> {
    commute
        .stops
        .iter()
        .map(|stop| StopArrivals {
            code: stop.code.clone(),
            name: stop.name.clone(),
            items: feed().items_for(&stop.code, &stop.buses, now),
        })
        .collect()
}

/// Assign each arrival a stagger row so pills that would overlap horizontally are
/// stacked on separate rows. Pill width is approximated as ~18% of the axis, so
/// arrivals closer than that many minutes go on different rows (capped at 3 rows;
/// extras reuse the top row). Returns the per-item rows and the row count (>= 1).
fn stagger_rows(minutes: &[i64], scale_max: u16) -> (Vec<i32>, i32) {
    const MAX_ROWS: usize = 3;
    // A pill occupies roughly this fraction of the axis width; arrivals closer
    // than that go on separate rows.
    let threshold = (i64::from(scale_max) * 22 / 100).max(1);
    // (original index, minute), processed in ascending-minute order.
    let mut order: Vec<(usize, i64)> = minutes.iter().copied().enumerate().collect();
    order.sort_by_key(|&(_, m)| m);
    let mut last: Vec<i64> = Vec::new(); // last minute placed on each row
    let mut rows = vec![0i32; minutes.len()];
    for (idx, m) in order {
        let free = last.iter().position(|&lastm| m - lastm >= threshold);
        let r = match free {
            Some(r) => {
                if let Some(l) = last.get_mut(r) {
                    *l = m;
                }
                r
            }
            None if last.len() < MAX_ROWS => {
                last.push(m);
                last.len() - 1
            }
            None => {
                let r = MAX_ROWS - 1;
                if let Some(l) = last.get_mut(r) {
                    *l = m;
                }
                r
            }
        };
        if let Some(slot) = rows.get_mut(idx) {
            *slot = i32::try_from(r).unwrap_or(0);
        }
    }
    (rows, i32::try_from(last.len().max(1)).unwrap_or(1))
}

/// Build the Slint timeline lanes for a commute's stops (UI thread — makes
/// `ModelRc`s). `scale_max` is the window duration in minutes, used to stagger
/// overlapping pills.
fn lanes_model(
    stops: &[StopArrivals],
    scale_max: i32,
    start_label: &str,
    end_label: &str,
) -> ModelRc<StopLane> {
    let scale = u16::try_from(scale_max.max(0)).unwrap_or(0);
    let lanes: Vec<StopLane> = stops
        .iter()
        .map(|sa| {
            let minutes: Vec<i64> = sa.items.iter().map(|it| it.minutes).collect();
            let (item_rows, row_count) = stagger_rows(&minutes, scale);
            StopLane {
                name: SharedString::from(sa.name.as_str()),
                code: SharedString::from(sa.code.as_str()),
                start_label: SharedString::from(start_label),
                end_label: SharedString::from(end_label),
                row_count,
                tags: ModelRc::new(VecModel::from(
                    sa.items
                        .iter()
                        .enumerate()
                        .map(|(i, it)| ArrivalTag {
                            buses: SharedString::from(it.buses.join("·")),
                            minutes: i32::try_from(it.minutes).unwrap_or(0),
                            row: item_rows.get(i).copied().unwrap_or(0),
                        })
                        .collect::<Vec<_>>(),
                )),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(lanes))
}

/// Tell the arrivals feed which stops the active commutes need, then rebuild
/// every list row from its latest responses. Runs on the UI thread, so no
/// network happens here.
pub fn refresh_arrivals(window: &AppWindow, store: &CommuteStore, store_path: &Path) {
    let now = now_sgt();
    let plans = active_stop_plans(&store.commutes, now);
    feed().set_plans(&plans, load_key(store_path).as_ref());

    let today = i32::from(now.weekday().number_days_from_monday());
    let mut rows: Vec<CommuteRow> = Vec::new();
    for (i, c) in store.commutes.iter().enumerate() {
        let active = c.is_active_at(now);
        let scale = i32::from(c.scale_minutes());
        let stops = if active {
            commute_stop_arrivals(c, now)
        } else {
            Vec::new()
        };
        let (start_label, end_label) = if active {
            format_timeline_labels(now, c.scale_minutes())
        } else {
            (String::new(), String::new())
        };
        rows.push(CommuteRow {
            label: SharedString::from(c.display_label()),
            active,
            index: i32::try_from(i).unwrap_or(-1),
            lanes: lanes_model(&stops, scale, &start_label, &end_label),
            scale_max: scale,
            days: ModelRc::new(VecModel::from(day_flags(c))),
            today,
            next_time: SharedString::from(next_time_line(c, now)),
            counts: SharedString::from(counts_line(c)),
        });
    }
    window.set_rows(ModelRc::new(VecModel::from(rows)));
}

#[cfg(test)]
mod tests {
    use super::stagger_rows;

    #[test]
    fn well_spread_arrivals_share_the_bottom_row() {
        // 30-min axis → ~5-min threshold; 0/7/20 are all far enough apart.
        let (rows, count) = stagger_rows(&[0, 7, 20], 30);
        assert_eq!(rows, vec![0, 0, 0]);
        assert_eq!(count, 1);
    }

    #[test]
    fn close_arrivals_stack_on_separate_rows() {
        // 90-min axis → ~16-min threshold; 3 and 7 are too close → row 0 and 1.
        let (rows, count) = stagger_rows(&[3, 7], 90);
        assert_eq!(rows, vec![0, 1]);
        assert_eq!(count, 2);
    }

    #[test]
    fn overflow_beyond_three_rows_reuses_the_top_row() {
        let (rows, count) = stagger_rows(&[0, 1, 2, 3], 90);
        assert_eq!(rows, vec![0, 1, 2, 2]);
        assert_eq!(count, 3);
    }

    #[test]
    fn empty_lane_reports_one_row() {
        let (rows, count) = stagger_rows(&[], 30);
        assert_eq!(rows.len(), 0);
        assert_eq!(count, 1);
    }
}
