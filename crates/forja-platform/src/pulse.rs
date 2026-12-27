/// How long the device keeps a force by itself. Short, so that a game that stops responding lets
/// go of the wheel.
pub(crate) const LENGTH_MS: u32 = 500;
/// Age at which a force that goes on is started again, well before it ends.
const RENEW_AFTER_MS: u64 = 200;

/// One force of one device, and when it was last started.
#[derive(Debug, Default)]
pub(crate) struct Pulse {
    level: i32,
    started_at: Option<u64>,
}

/// What to tell the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    Nothing,
    /// Change the level of the force that is playing.
    Change,
    /// Set the level and play it for [`LENGTH_MS`].
    Start,
    Stop,
}

impl Pulse {
    /// The order that leaves the force at `level`. Devices are slow, so it is mostly nothing.
    pub(crate) fn set(&mut self, level: i32, now_ms: u64) -> Order {
        let has_changed = level != self.level;
        self.level = level;
        let is_fresh = |started: u64| now_ms.saturating_sub(started) < RENEW_AFTER_MS;
        match self.started_at {
            Some(_) if level == 0 => {
                self.started_at = None;
                Order::Stop
            }
            None if level == 0 => Order::Nothing,
            Some(started) if is_fresh(started) && has_changed => Order::Change,
            Some(started) if is_fresh(started) => Order::Nothing,
            _ => {
                self.started_at = Some(now_ms);
                Order::Start
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_force_is_renewed_before_it_ends_and_stops_once() {
        let mut pulse = Pulse::default();
        let orders = [(0, 0), (5, 10), (5, 20), (7, 30), (7, 209), (7, 210), (0, 220), (0, 230)];
        let orders = orders.map(|(level, now)| pulse.set(level, now));
        use Order::{Change, Nothing, Start, Stop};
        assert_eq!(orders, [Nothing, Start, Nothing, Change, Nothing, Start, Stop, Nothing]);
        assert!(RENEW_AFTER_MS * 2 < u64::from(LENGTH_MS));
    }
}
