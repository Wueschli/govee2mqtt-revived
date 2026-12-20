//! Which device a dropped AWS IoT connection is to be blamed on.
//!
//! Govee's account API can go on listing a device topic that the account may
//! no longer publish to, and AWS IoT closes a client that publishes outside
//! its policy. Asking such a device for its status then costs a reconnect on
//! every poll round, and the status replies of the other devices asked at that
//! moment are lost with the connection (revived#61, from peas).
//!
//! This only keeps the accounts: `State` asks it who was asked just before a
//! drop, and what to do about it.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// A connection that drops this soon after a status request is put down to the
/// devices asked in that time
pub const DROP_WINDOW: Duration = Duration::from_secs(3);

/// How long a device that has been found to drop the connection is left alone
pub const SUSPENDED_FOR: Duration = Duration::from_secs(6 * 60 * 60);

/// A device that may have dropped the connection is asked again only when
/// nothing else has been asked this recently, so that the next drop can be
/// put down to it alone
pub const SOLO_GAP: Duration = Duration::from_secs(5);

/// Requests older than this are of no use any more
const REMEMBERED_FOR: Duration = Duration::from_secs(10);

/// What a drop of the connection means for the devices asked just before it
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DropVerdict {
    /// The device that caused it, when it was the only one asked in the window
    pub culprit: Option<String>,
    /// Devices whose replies were lost with the connection, and that are to be
    /// asked again soon
    pub unanswered: Vec<String>,
}

#[derive(Debug, Default)]
pub struct IotDrops {
    /// The devices asked lately, oldest first
    recent: VecDeque<(String, Instant)>,
    /// Devices that were asked in the same moment as a drop, along with others
    solo: Vec<String>,
    /// Devices not to be asked, and until when
    suspended: HashMap<String, Instant>,
}

impl IotDrops {
    /// A status request has been published for `device_id`
    pub fn asked(&mut self, device_id: &str, now: Instant) {
        self.forget_old(now);
        self.recent.push_back((device_id.to_string(), now));
    }

    /// Whether `device_id` is not to be asked over IoT at all for now
    pub fn is_suspended(&mut self, device_id: &str, now: Instant) -> bool {
        match self.suspended.get(device_id) {
            Some(until) if *until > now => true,
            Some(_) => {
                self.suspended.remove(device_id);
                false
            }
            None => false,
        }
    }

    /// Whether `device_id` is to wait for its turn: it may have dropped the
    /// connection, and something else was asked a moment ago
    pub fn is_deferred(&mut self, device_id: &str, now: Instant) -> bool {
        self.forget_old(now);
        self.solo.iter().any(|id| id == device_id)
            && self
                .recent
                .iter()
                .any(|(id, at)| id != device_id && now.duration_since(*at) < SOLO_GAP)
    }

    /// The connection has dropped
    pub fn dropped(&mut self, now: Instant) -> DropVerdict {
        self.forget_old(now);
        let mut asked: Vec<String> = vec![];
        for (id, at) in &self.recent {
            if now.duration_since(*at) <= DROP_WINDOW && !asked.contains(id) {
                asked.push(id.clone());
            }
        }
        // The same drop is not reported to anyone twice
        self.recent.clear();

        match asked.as_slice() {
            [] => DropVerdict::default(),
            [only] => {
                self.solo.retain(|id| id != only);
                self.suspended.insert(only.clone(), now + SUSPENDED_FOR);
                DropVerdict {
                    culprit: Some(only.clone()),
                    unanswered: vec![],
                }
            }
            _ => {
                for id in &asked {
                    if !self.solo.contains(id) {
                        self.solo.push(id.clone());
                    }
                }
                DropVerdict {
                    culprit: None,
                    unanswered: asked,
                }
            }
        }
    }

    fn forget_old(&mut self, now: Instant) {
        while self
            .recent
            .front()
            .is_some_and(|(_, at)| now.duration_since(*at) > REMEMBERED_FOR)
        {
            self.recent.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(base: Instant, n: u64) -> Instant {
        base + Duration::from_secs(n)
    }

    /// revived#61: a drop right after one request is that device's doing, and
    /// it is left alone for a long while
    #[test]
    fn a_drop_after_one_request_suspends_that_device() {
        let t0 = Instant::now();
        let mut drops = IotDrops::default();
        drops.asked("A", t0);
        let verdict = drops.dropped(secs(t0, 1));
        assert_eq!(verdict.culprit.as_deref(), Some("A"));
        assert!(verdict.unanswered.is_empty());

        assert!(drops.is_suspended("A", secs(t0, 2)));
        assert!(!drops.is_suspended("B", secs(t0, 2)));
        // For a long while, then it is tried again
        assert!(drops.is_suspended("A", t0 + SUSPENDED_FOR - Duration::from_secs(1)));
        assert!(!drops.is_suspended("A", t0 + SUSPENDED_FOR + Duration::from_secs(2)));
    }

    /// Several devices asked in the same moment: nobody can be blamed yet, but
    /// every one of them has lost its reply
    #[test]
    fn a_drop_after_several_requests_blames_none_and_asks_all_again() {
        let t0 = Instant::now();
        let mut drops = IotDrops::default();
        drops.asked("A", t0);
        drops.asked("B", secs(t0, 1));
        drops.asked("C", secs(t0, 2));
        let verdict = drops.dropped(secs(t0, 2));
        assert_eq!(verdict.culprit, None);
        assert_eq!(verdict.unanswered, ["A", "B", "C"]);
        assert!(!drops.is_suspended("A", secs(t0, 3)));
    }

    /// The ones that may be to blame take turns, so that the next drop has one
    /// request to be put down to
    #[test]
    fn devices_that_may_be_to_blame_are_asked_one_at_a_time() {
        let t0 = Instant::now();
        let mut drops = IotDrops::default();
        drops.asked("A", t0);
        drops.asked("B", t0);
        drops.dropped(secs(t0, 1));

        // Nothing was asked lately, so A goes first
        assert!(!drops.is_deferred("A", secs(t0, 30)));
        drops.asked("A", secs(t0, 30));
        // B waits while A's request is fresh
        assert!(drops.is_deferred("B", secs(t0, 31)));
        // A device that was never part of a drop is not held back
        assert!(!drops.is_deferred("Z", secs(t0, 31)));

        // A on its own drops the connection: now it is known
        let verdict = drops.dropped(secs(t0, 31));
        assert_eq!(verdict.culprit.as_deref(), Some("A"));
        assert!(drops.is_suspended("A", secs(t0, 32)));
        // and B has its turn
        assert!(!drops.is_deferred("B", secs(t0, 32)));
    }

    #[test]
    fn a_device_waits_for_its_turn_only_a_few_seconds() {
        let t0 = Instant::now();
        let mut drops = IotDrops::default();
        drops.asked("A", t0);
        drops.asked("B", t0);
        drops.dropped(t0);

        drops.asked("A", secs(t0, 30));
        assert!(drops.is_deferred("B", secs(t0, 31)));
        assert!(!drops.is_deferred("B", secs(t0, 36)));
    }

    #[test]
    fn a_drop_with_no_recent_request_blames_nobody() {
        let t0 = Instant::now();
        let mut drops = IotDrops::default();
        assert_eq!(drops.dropped(t0), DropVerdict::default());

        drops.asked("A", t0);
        // Too long after the request for it to be the reason
        assert_eq!(drops.dropped(secs(t0, 5)), DropVerdict::default());
        assert!(!drops.is_suspended("A", secs(t0, 6)));
    }

    #[test]
    fn one_drop_is_blamed_once() {
        let t0 = Instant::now();
        let mut drops = IotDrops::default();
        drops.asked("A", t0);
        assert!(drops.dropped(secs(t0, 1)).culprit.is_some());
        // Libmosquitto can report the same drop twice
        assert_eq!(drops.dropped(secs(t0, 1)), DropVerdict::default());
    }

    #[test]
    fn a_device_asked_twice_in_the_window_is_one_device() {
        let t0 = Instant::now();
        let mut drops = IotDrops::default();
        drops.asked("A", t0);
        drops.asked("A", secs(t0, 1));
        assert_eq!(drops.dropped(secs(t0, 2)).culprit.as_deref(), Some("A"));
    }
}
