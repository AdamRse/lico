//! Time-based input rules, written as pure state machines fed with `Instant`s so they are
//! unit-tested without sleeping: hold-to-repeat (`Repeater`) and hold-a-combo (`ComboHold`).
//! Callers block on their event source until `deadline()`, so nothing runs while idle.

use std::collections::HashSet;
use std::hash::Hash;
use std::time::{Duration, Instant};

use crate::action::NavAction;

/// Repeats the last held direction: first after `delay`, then every `interval`.
#[derive(Debug, Clone)]
pub struct Repeater<D> {
    delay: Duration,
    interval: Duration,
    held: Option<Held<D>>,
}

#[derive(Debug, Clone)]
struct Held<D> {
    device: D,
    action: NavAction,
    next: Instant,
}

impl<D: PartialEq + Copy> Repeater<D> {
    pub fn new(delay: Duration, interval: Duration) -> Self {
        Self {
            delay,
            interval,
            held: None,
        }
    }

    /// An action was pressed: directions start repeating (replacing the previous one).
    pub fn press(&mut self, device: D, action: NavAction, now: Instant) {
        if action.repeats() {
            self.held = Some(Held {
                device,
                action,
                next: now + self.delay,
            });
        }
    }

    /// An action was released: stops its repeat if it is the held one.
    pub fn release(&mut self, device: D, action: NavAction) {
        if self
            .held
            .as_ref()
            .is_some_and(|h| h.device == device && h.action == action)
        {
            self.held = None;
        }
    }

    /// Stops any repeat (device gone, navigation paused).
    pub fn clear(&mut self) {
        self.held = None;
    }

    /// When the next repeat is due, if any.
    pub fn deadline(&self) -> Option<Instant> {
        self.held.as_ref().map(|h| h.next)
    }

    /// Returns the repeated action if due. A late call fires once (no burst).
    pub fn fire(&mut self, now: Instant) -> Option<NavAction> {
        let held = self.held.as_mut()?;
        if now < held.next {
            return None;
        }
        held.next = now + self.interval;
        Some(held.action)
    }
}

/// Detects a button combo held on one device for `hold` (gamepad emergency exit).
#[derive(Debug, Clone)]
pub struct ComboHold<D, B> {
    combo: Vec<B>,
    hold: Duration,
    pressed: Vec<(D, HashSet<B>)>,
    since: Option<Instant>,
    fired: bool,
}

impl<D: PartialEq + Copy, B: Eq + Hash + Copy> ComboHold<D, B> {
    /// An empty `combo` disables detection.
    pub fn new(combo: Vec<B>, hold: Duration) -> Self {
        Self {
            combo,
            hold,
            pressed: Vec::new(),
            since: None,
            fired: false,
        }
    }

    /// Buttons this tracker cares about.
    pub fn watches(&self, button: B) -> bool {
        self.combo.contains(&button)
    }

    /// Records a press/release of a combo button.
    pub fn update(&mut self, device: D, button: B, pressed: bool, now: Instant) {
        if !self.watches(button) {
            return;
        }
        let set = match self.pressed.iter_mut().find(|(d, _)| *d == device) {
            Some((_, set)) => set,
            None => {
                self.pressed.push((device, HashSet::new()));
                let last = self.pressed.len() - 1;
                &mut self.pressed[last].1
            }
        };
        if pressed {
            set.insert(button);
        } else {
            set.remove(&button);
        }
        let complete = self
            .pressed
            .iter()
            .any(|(_, set)| self.combo.iter().all(|b| set.contains(b)));
        if !complete {
            self.since = None;
            self.fired = false;
        } else if self.since.is_none() {
            self.since = Some(now);
        }
    }

    /// Forgets a device (unplugged).
    pub fn remove_device(&mut self, device: D, now: Instant) {
        if let Some(pos) = self.pressed.iter().position(|(d, _)| *d == device) {
            let buttons: Vec<B> = self.pressed[pos].1.iter().copied().collect();
            for b in buttons {
                self.update(device, b, false, now);
            }
            self.pressed.remove(pos);
        }
    }

    /// When the combo will have been held long enough, if it is being held.
    pub fn deadline(&self) -> Option<Instant> {
        match (self.since, self.fired) {
            (Some(since), false) => Some(since + self.hold),
            _ => None,
        }
    }

    /// True once per hold, when the hold time is reached.
    pub fn fire(&mut self, now: Instant) -> bool {
        match self.deadline() {
            Some(deadline) if now >= deadline => {
                self.fired = true;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn repeat_waits_delay_then_interval() {
        let t0 = Instant::now();
        let mut r = Repeater::new(400 * MS, 90 * MS);
        r.press(0, NavAction::Down, t0);
        assert_eq!(r.deadline(), Some(t0 + 400 * MS));
        assert_eq!(r.fire(t0 + 399 * MS), None);
        assert_eq!(r.fire(t0 + 400 * MS), Some(NavAction::Down));
        assert_eq!(r.deadline(), Some(t0 + 490 * MS));
        // Late by a lot: one repeat only, then a fresh interval.
        assert_eq!(r.fire(t0 + 2000 * MS), Some(NavAction::Down));
        assert_eq!(r.deadline(), Some(t0 + 2090 * MS));
        r.release(0, NavAction::Down);
        assert_eq!(r.deadline(), None);
    }

    #[test]
    fn non_directions_do_not_repeat() {
        let mut r = Repeater::new(MS, MS);
        r.press(0, NavAction::Confirm, Instant::now());
        assert_eq!(r.deadline(), None);
    }

    #[test]
    fn only_the_held_device_and_action_release() {
        let t0 = Instant::now();
        let mut r = Repeater::new(MS, MS);
        r.press(1, NavAction::Left, t0);
        r.release(2, NavAction::Left);
        r.release(1, NavAction::Right);
        assert!(r.deadline().is_some());
        r.press(1, NavAction::Right, t0); // newest direction wins
        r.release(1, NavAction::Left);
        assert_eq!(r.fire(t0 + MS), Some(NavAction::Right));
    }

    #[test]
    fn combo_fires_once_after_hold() {
        let t0 = Instant::now();
        let mut c = ComboHold::new(vec!['s', 't'], 3000 * MS);
        c.update(0, 's', true, t0);
        assert_eq!(c.deadline(), None);
        c.update(0, 't', true, t0 + 100 * MS);
        assert_eq!(c.deadline(), Some(t0 + 3100 * MS));
        assert!(!c.fire(t0 + 3000 * MS));
        assert!(c.fire(t0 + 3100 * MS));
        assert!(!c.fire(t0 + 9000 * MS));
        assert_eq!(c.deadline(), None);
        // Release and press again: a new hold.
        c.update(0, 't', false, t0 + 9100 * MS);
        c.update(0, 't', true, t0 + 9200 * MS);
        assert_eq!(c.deadline(), Some(t0 + 12200 * MS));
    }

    #[test]
    fn combo_needs_one_device_and_ignores_others() {
        let t0 = Instant::now();
        let mut c = ComboHold::new(vec!['s', 't'], MS);
        c.update(0, 's', true, t0);
        c.update(1, 't', true, t0);
        assert_eq!(c.deadline(), None);
        c.update(0, 'x', true, t0);
        assert!(!c.watches('x'));
        c.update(0, 't', true, t0);
        assert!(c.deadline().is_some());
        c.remove_device(0, t0);
        assert_eq!(c.deadline(), None);
    }

    #[test]
    fn empty_combo_is_disabled() {
        let mut c: ComboHold<u8, char> = ComboHold::new(Vec::new(), MS);
        c.update(0, 's', true, Instant::now());
        assert_eq!(c.deadline(), None);
    }
}
