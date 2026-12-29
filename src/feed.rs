//! Process-global arrivals feed: one background thread that polls LTA for every
//! stop the active commutes care about. The UI and the Android notification
//! read the latest responses synchronously (no network on the UI thread).

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use sgbr_core::commute::schedule::StopPlan;
use sgbr_core::error::CoreError;
use sgbr_core::lta::account_key::AccountKey;
use sgbr_core::lta::arrival::{ArrivalItem, arrival_items};
use sgbr_core::lta::client::LtaClient;
use sgbr_core::lta::model::BusArrivalResponse;
use time::OffsetDateTime;

/// How often `DataMall` refreshes its bus arrivals; polling faster is waste.
const POLL_INTERVAL: Duration = Duration::from_secs(20);

type Fetch = Box<dyn Fn(&AccountKey, &str) -> Result<BusArrivalResponse, CoreError> + Send + Sync>;

/// Everything the feed knows, behind one lock so the thread's lifecycle, the
/// plan and the results can never disagree.
#[derive(Default)]
struct State {
    /// Stops to poll. Empty when no commute is active.
    stops: Vec<String>,
    key: Option<AccountKey>,
    /// The key `DataMall` last answered with `401`. Not used again until it is
    /// re-entered or replaced.
    rejected: Option<AccountKey>,
    /// Bumped whenever `stops` or `key` changes, to restart the poll cycle.
    generation: u64,
    /// Whether the polling thread is alive.
    running: bool,
    /// Whether every stop has been tried since the last `generation` bump.
    polled: bool,
    /// Whether the last request failed.
    offline: bool,
    responses: HashMap<String, BusArrivalResponse>,
}

/// Process-global arrivals cache, fed by one background polling thread.
#[allow(
    missing_debug_implementations,
    reason = "holds boxed closures, which cannot derive Debug"
)]
pub struct ArrivalsFeed {
    state: Mutex<State>,
    changed: Condvar,
    fetch: Fetch,
    /// Called on the polling thread whenever there is something new to show.
    listeners: Mutex<Vec<Box<dyn Fn() + Send>>>,
}

/// The single process-wide feed instance.
pub fn feed() -> &'static ArrivalsFeed {
    static FEED: OnceLock<ArrivalsFeed> = OnceLock::new();
    FEED.get_or_init(|| {
        let client = LtaClient::default();
        ArrivalsFeed::new(Box::new(move |key, code| client.arrivals(key, code)))
    })
}

impl ArrivalsFeed {
    fn new(fetch: Fetch) -> Self {
        Self {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            fetch,
            listeners: Mutex::new(Vec::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Set what to poll and with which key. Cheap to call repeatedly: nothing
    /// happens unless something changed. Starts the polling thread when there
    /// is something to poll; the thread exits by itself when there isn't.
    pub fn set_plans(&'static self, plans: &[StopPlan], key: Option<&AccountKey>) {
        let mut stops: Vec<String> = plans.iter().map(|p| p.code.clone()).collect();
        stops.sort();
        stops.dedup();
        let mut state = self.lock();
        let key = key.filter(|k| state.rejected.as_ref() != Some(*k)).cloned();
        if key.is_some() {
            state.rejected = None;
        }
        if state.stops != stops || state.key != key {
            state.responses.retain(|code, _| stops.contains(code));
            state.stops = stops;
            state.key = key;
            state.generation = state.generation.wrapping_add(1);
            state.polled = false;
            state.offline = false;
            self.changed.notify_all();
        }
        if !state.running && !state.stops.is_empty() && state.key.is_some() {
            state.running = true;
            drop(state);
            std::thread::spawn(move || self.run());
        }
    }

    /// Poll until there is nothing left to poll or the key is rejected.
    fn run(&self) {
        loop {
            let (stops, key, generation) = {
                let mut state = self.lock();
                match state.key.clone() {
                    Some(key) if !state.stops.is_empty() => {
                        (state.stops.clone(), key, state.generation)
                    }
                    _ => {
                        state.running = false;
                        return;
                    }
                }
            };
            for code in &stops {
                let result = (self.fetch)(&key, code);
                let mut state = self.lock();
                if state.generation != generation {
                    break;
                }
                match result {
                    Ok(response) => {
                        state.offline = false;
                        state.responses.insert(code.clone(), response);
                    }
                    Err(CoreError::Unauthorized) => {
                        state.rejected = state.key.take();
                        state.polled = true;
                        state.running = false;
                        drop(state);
                        self.changed.notify_all();
                        self.notify_listeners();
                        return;
                    }
                    Err(_) => state.offline = true,
                }
                drop(state);
                self.notify_listeners();
            }
            let mut state = self.lock();
            if state.generation == generation {
                state.polled = true;
            }
            self.changed.notify_all();
            drop(
                self.changed
                    .wait_timeout_while(state, POLL_INTERVAL, |s| s.generation == generation)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }

    fn notify_listeners(&self) {
        for listener in self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
        {
            listener();
        }
    }

    /// Upcoming arrivals at `code` for the `tracked` buses. Counted down from
    /// the last response, so they stay right between polls and while offline.
    pub fn items_for(
        &self,
        code: &str,
        tracked: &[String],
        now: OffsetDateTime,
    ) -> Vec<ArrivalItem> {
        self.lock()
            .responses
            .get(code)
            .map_or_default(|response| arrival_items(tracked, response, now))
    }

    /// Whether `DataMall` rejected the current key.
    pub fn key_rejected(&self) -> bool {
        self.lock().rejected.is_some()
    }

    /// Forget a rejection, because `DataMall` has just accepted a key.
    pub fn clear_rejection(&self) {
        self.lock().rejected = None;
    }

    /// Whether the last request to `DataMall` failed.
    pub fn is_offline(&self) -> bool {
        self.lock().offline
    }

    /// Wait up to `timeout` for the first round of requests to finish, so the
    /// Android notification's first render has something to show.
    #[cfg_attr(
        not(any(test, target_os = "android")),
        allow(dead_code, reason = "only the Android bridge calls this")
    )]
    pub fn wait_first(&self, timeout: Duration) -> bool {
        self.changed
            .wait_timeout_while(self.lock(), timeout, |s| !s.polled)
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .polled
    }

    /// Register a change listener, called on the polling thread.
    pub fn add_listener(&self, listener: impl Fn() + Send + 'static) {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Box::new(listener));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use sgbr_core::commute::schedule::StopPlan;
    use sgbr_core::error::CoreError;
    use sgbr_core::lta::account_key::AccountKey;
    use sgbr_core::lta::model::{BusArrivalResponse, NextBus, Service};
    use time::macros::datetime;

    use super::ArrivalsFeed;

    const WAIT: Duration = Duration::from_secs(5);

    fn plan(code: &str) -> StopPlan {
        StopPlan {
            code: code.to_owned(),
            name: String::new(),
            buses: vec!["15".to_owned()],
        }
    }

    fn key(raw: &str) -> AccountKey {
        AccountKey::parse(raw).expect("usable key")
    }

    /// Bus 15 arrives at `code` at 08:18.
    fn response(code: &str) -> BusArrivalResponse {
        let bus = |time: &str| NextBus {
            estimated_arrival: time.to_owned(),
        };
        BusArrivalResponse {
            bus_stop_code: code.to_owned(),
            services: vec![Service {
                service_no: "15".to_owned(),
                next_bus: bus("2026-06-21T08:18:00+08:00"),
                next_bus2: bus(""),
                next_bus3: bus(""),
            }],
        }
    }

    /// An independent feed (not the process-global one), leaked for the
    /// `'static` lifetime `set_plans` needs. Also returns its request counter.
    fn feed_with(
        fetch: impl Fn(&AccountKey, &str) -> Result<BusArrivalResponse, CoreError>
        + Send
        + Sync
        + 'static,
    ) -> (&'static ArrivalsFeed, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let feed = Box::leak(Box::new(ArrivalsFeed::new(Box::new(move |key, code| {
            counter.fetch_add(1, Ordering::SeqCst);
            fetch(key, code)
        }))));
        (feed, calls)
    }

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < WAIT, "timed out waiting until {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn arrivals_count_down_without_another_request() {
        let (feed, calls) = feed_with(|_, code| Ok(response(code)));
        feed.set_plans(&[plan("83139")], Some(&key("k")));
        assert!(feed.wait_first(WAIT));
        let minutes = |now| {
            feed.items_for("83139", &["15".to_owned()], now)
                .first()
                .map(|item| item.minutes)
        };
        assert_eq!(minutes(datetime!(2026-06-21 08:10 +8)), Some(8));
        assert_eq!(minutes(datetime!(2026-06-21 08:15 +8)), Some(3));
        assert_eq!(minutes(datetime!(2026-06-21 08:20 +8)), None);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_same_plan_in_another_order_does_not_poll_again() {
        let (feed, calls) = feed_with(|_, code| Ok(response(code)));
        feed.set_plans(&[plan("1"), plan("2")], Some(&key("k")));
        assert!(feed.wait_first(WAIT));
        feed.set_plans(&[plan("2"), plan("1")], Some(&key("k")));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_changed_plan_polls_at_once_and_forgets_old_stops() {
        let (feed, _) = feed_with(|_, code| Ok(response(code)));
        feed.set_plans(&[plan("1")], Some(&key("k")));
        assert!(feed.wait_first(WAIT));
        feed.set_plans(&[plan("2")], Some(&key("k")));
        assert!(feed.wait_first(WAIT));
        let now = datetime!(2026-06-21 08:10 +8);
        assert_eq!(feed.items_for("1", &["15".to_owned()], now).len(), 0);
        assert_eq!(feed.items_for("2", &["15".to_owned()], now).len(), 1);
    }

    #[test]
    fn an_empty_plan_stops_the_thread() {
        let (feed, _) = feed_with(|_, code| Ok(response(code)));
        feed.set_plans(&[plan("1")], Some(&key("k")));
        assert!(feed.wait_first(WAIT));
        feed.set_plans(&[], Some(&key("k")));
        wait_until("the thread has stopped", || !feed.lock().running);
    }

    #[test]
    fn a_rejected_key_is_not_retried_until_it_is_accepted_again() {
        let (feed, calls) = feed_with(|_, _| Err(CoreError::Unauthorized));
        feed.set_plans(&[plan("1"), plan("2")], Some(&key("bad")));
        assert!(feed.wait_first(WAIT));
        wait_until("the thread has stopped", || !feed.lock().running);
        assert!(feed.key_rejected());
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        feed.set_plans(&[plan("1"), plan("2")], Some(&key("bad")));
        assert!(feed.key_rejected());
        assert!(!feed.lock().running);

        feed.clear_rejection();
        feed.set_plans(&[plan("1")], Some(&key("bad")));
        wait_until("it has polled again", || calls.load(Ordering::SeqCst) == 2);
    }

    #[test]
    fn failures_report_offline_and_end_the_first_wait() {
        let (feed, _) = feed_with(|_, _| Err(CoreError::Http("down".to_owned())));
        feed.set_plans(&[plan("1")], Some(&key("k")));
        assert!(feed.wait_first(WAIT));
        assert!(feed.is_offline());
        assert!(!feed.key_rejected());
    }

    #[test]
    fn listeners_hear_about_every_response() {
        let (feed, _) = feed_with(|_, code| Ok(response(code)));
        let heard = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&heard);
        feed.add_listener(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        feed.set_plans(&[plan("1"), plan("2")], Some(&key("k")));
        assert!(feed.wait_first(WAIT));
        assert_eq!(heard.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn nothing_is_polled_without_a_key() {
        let (feed, calls) = feed_with(|_, code| Ok(response(code)));
        feed.set_plans(&[plan("1")], None);
        assert!(!feed.wait_first(Duration::from_millis(50)));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
