//! Short-lived observations from the camera, independent of widget visibility.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FRESH_FOR: Duration = Duration::from_secs(4);
const ARRIVAL: Duration = Duration::from_secs(1);
const DEPARTURE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Present,
    Vacant,
    Unknown,
}

struct Observation {
    status: Status,
    since: Instant,
    received: Instant,
}

#[derive(Clone, Default)]
pub struct Sensor(Arc<Mutex<Option<Observation>>>);

impl Sensor {
    pub fn record(&self, status: Status) {
        self.record_at(status, Instant::now());
    }

    fn record_at(&self, status: Status, now: Instant) {
        let mut observation = self.0.lock().unwrap();
        *observation = if status == Status::Unknown {
            None
        } else {
            let since = observation
                .as_ref()
                .filter(|old| old.status == status && now.duration_since(old.received) < FRESH_FOR)
                .map_or(now, |old| old.since);
            Some(Observation { status, since, received: now })
        };
    }

    pub fn current(&self) -> Option<(Status, Duration)> {
        self.current_at(Instant::now())
    }

    fn current_at(&self, now: Instant) -> Option<(Status, Duration)> {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .filter(|observation| now.saturating_duration_since(observation.received) < FRESH_FOR)
            // Count time between reports, so one frame can never satisfy the arrival debounce.
            .map(|observation| (observation.status, observation.received.duration_since(observation.since)))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Keep,
    Wake,
    Sleep,
}

#[derive(Default)]
pub struct Policy {
    pub manual_off: bool,
}

impl Policy {
    pub fn action(
        &mut self,
        observation: Option<(Status, Duration)>,
        off: bool,
        quiet: bool,
        idle: Duration,
        sleep_after: Duration,
    ) -> Action {
        match observation {
            Some((Status::Vacant, span)) => {
                if span >= DEPARTURE {
                    self.manual_off = false;
                }
                if !off && span >= sleep_after && idle >= sleep_after {
                    return Action::Sleep;
                }
            }
            Some((Status::Present, span)) if off && !quiet && !self.manual_off && span >= ARRIVAL => {
                return Action::Wake;
            }
            _ => (),
        }
        Action::Keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fresh_consecutive_reports_count() {
        let sensor = Sensor::default();
        let now = Instant::now();
        sensor.record_at(Status::Present, now);
        assert_eq!(sensor.current_at(now + ARRIVAL).unwrap().1, Duration::ZERO);
        sensor.record_at(Status::Present, now + ARRIVAL);
        assert_eq!(sensor.current_at(now + ARRIVAL).unwrap().1, ARRIVAL);
        let later = now + ARRIVAL + FRESH_FOR;
        assert!(sensor.current_at(later).is_none());
        sensor.record_at(Status::Present, later);
        assert_eq!(sensor.current_at(later).unwrap().1, Duration::ZERO);
        sensor.record_at(Status::Unknown, later);
        assert!(sensor.current_at(later).is_none());
    }

    #[test]
    fn quiet_hours_and_manual_off_gate_wake_until_confirmed_departure() {
        let mut policy = Policy::default();
        let present = Some((Status::Present, ARRIVAL));
        let timeout = Duration::from_secs(45);
        let idle = Duration::ZERO;

        assert_eq!(policy.action(present, true, true, idle, timeout), Action::Keep);
        assert_eq!(policy.action(present, true, false, idle, timeout), Action::Wake);
        policy.manual_off = true;
        assert_eq!(policy.action(None, true, false, idle, timeout), Action::Keep);
        assert_eq!(policy.action(present, true, false, idle, timeout), Action::Keep);
        policy.action(Some((Status::Vacant, ARRIVAL)), true, false, idle, timeout);
        assert!(policy.manual_off);
        policy.action(Some((Status::Vacant, DEPARTURE)), true, false, idle, timeout);
        assert_eq!(policy.action(present, true, false, idle, timeout), Action::Wake);
    }

    #[test]
    fn sleep_requires_confirmed_vacancy_and_no_recent_activity() {
        let mut policy = Policy::default();
        let timeout = Duration::from_secs(45);
        let vacant = Some((Status::Vacant, timeout));
        assert_eq!(policy.action(None, false, true, timeout, timeout), Action::Keep);
        assert_eq!(policy.action(vacant, false, true, Duration::ZERO, timeout), Action::Keep);
        assert_eq!(policy.action(vacant, false, true, timeout, timeout), Action::Sleep);
    }
}
