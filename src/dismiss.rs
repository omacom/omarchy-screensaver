//! Decides when the overlay may leave, so the input that dismisses it never reaches the window underneath.

use std::time::{Duration, Instant};

use wayland_client::backend::ObjectId;

/// Long enough for the click after a nudge or the rest of a mashed key, short enough not to eat real work.
const SETTLE: Duration = Duration::from_millis(500);
/// A wheel flick or a touchpad's momentum arrives as many events; a gap this long ends it.
const SCROLL_GAP: Duration = Duration::from_millis(150);
/// The overlay is invisible while it waits, so a release that never comes must not trap the user behind it.
const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Held {
    Key(u32),
    Button(u32),
    Touch(i32),
    PenTip(ObjectId),
    PenButton(ObjectId, u32),
}

#[derive(Default)]
pub struct Dismissal {
    woken: Option<Instant>,
    scrolled: Option<Instant>,
    held: Vec<Held>,
}

impl Dismissal {
    pub fn woken(&self) -> bool {
        self.woken.is_some()
    }

    pub fn wake(&mut self, now: Instant) {
        self.woken.get_or_insert(now);
    }

    pub fn press(&mut self, input: Held, now: Instant) {
        self.wake(now);
        self.hold(input);
    }

    /// Tracks input that was already down when the overlay got focus, which is not a reason to leave.
    pub fn hold(&mut self, input: Held) {
        if !self.held.contains(&input) {
            self.held.push(input);
        }
    }

    pub fn scroll(&mut self, now: Instant) {
        self.wake(now);
        self.scrolled = Some(now);
    }

    pub fn release(&mut self, input: &Held) {
        self.held.retain(|held| held != input);
    }

    pub fn release_where(&mut self, matches: impl Fn(&Held) -> bool) {
        self.held.retain(|held| !matches(held));
    }

    pub fn finished(&self, now: Instant) -> bool {
        let Some(woken) = self.woken else {
            return false;
        };
        let elapsed = now.saturating_duration_since(woken);
        let scrolling = self
            .scrolled
            .is_some_and(|scrolled| now.saturating_duration_since(scrolled) < SCROLL_GAP);
        elapsed >= LIMIT || (elapsed >= SETTLE && self.held.is_empty() && !scrolling)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn nothing_finishes_before_input() {
        let start = Instant::now();
        let mut dismissal = Dismissal::default();
        dismissal.hold(Held::Key(28));
        assert!(!dismissal.woken());
        assert!(!dismissal.finished(start + LIMIT * 2));
    }

    #[test]
    fn movement_stays_absorbed_through_the_click_that_follows() {
        let start = Instant::now();
        let mut dismissal = Dismissal::default();
        dismissal.wake(start);
        dismissal.press(Held::Button(0x110), start + ms(450));
        assert!(!dismissal.finished(start + SETTLE));
        dismissal.release(&Held::Button(0x110));
        assert!(dismissal.finished(start + ms(530)));
    }

    #[test]
    fn continued_movement_does_not_extend_the_wait() {
        let start = Instant::now();
        let mut dismissal = Dismissal::default();
        dismissal.wake(start);
        dismissal.wake(start + ms(450));
        assert!(dismissal.finished(start + SETTLE));
    }

    #[test]
    fn every_held_input_must_be_released() {
        let start = Instant::now();
        let mut dismissal = Dismissal::default();
        dismissal.press(Held::Key(30), start);
        dismissal.press(Held::Touch(0), start);
        dismissal.release(&Held::Key(30));
        assert!(!dismissal.finished(start + SETTLE));
        dismissal.release_where(|held| matches!(held, Held::Touch(_)));
        assert!(dismissal.finished(start + SETTLE));
    }

    #[test]
    fn a_scroll_is_absorbed_until_it_stops() {
        let start = Instant::now();
        let mut dismissal = Dismissal::default();
        dismissal.scroll(start);
        dismissal.scroll(start + ms(480));
        assert!(!dismissal.finished(start + SETTLE));
        assert!(dismissal.finished(start + ms(480) + SCROLL_GAP));
    }

    #[test]
    fn a_lost_release_cannot_trap_the_user() {
        let start = Instant::now();
        let mut dismissal = Dismissal::default();
        dismissal.press(Held::Key(30), start);
        assert!(!dismissal.finished(start + LIMIT - ms(1)));
        assert!(dismissal.finished(start + LIMIT));
    }
}
