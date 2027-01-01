//! Lets another program, such as an editor, direct what a person plays: pause it, play it tick by
//! tick and close it.
//!
//! Each order is a JSON object in a line of the standard input. The answer is where the game is, in
//! a line of the standard output. There is one more when the game begins, and the last line of all
//! is the answer of the command.

#[cfg(not(target_arch = "wasm32"))]
use std::io::{self, BufRead, Read};
use std::sync::mpsc::{Receiver, TryRecvError};
#[cfg(not(target_arch = "wasm32"))]
use std::{sync::mpsc, thread};

use serde::Deserialize;
use serde_json::{Value, json};

#[cfg(not(target_arch = "wasm32"))]
const MAX_LINE_BYTES: u64 = 4096;

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "order", rename_all = "snake_case", deny_unknown_fields)]
enum Order {
    Pause {},
    Resume {},
    /// Plays so many ticks and stays paused.
    Step {
        #[serde(default = "one")]
        ticks: u32,
    },
    Close {},
}

fn one() -> u32 {
    1
}

/// What another program wants of the game now. Without one, the game goes on.
#[derive(Default)]
pub(crate) struct Orders {
    received: Option<Receiver<Result<Order, String>>>,
    is_paused: bool,
    /// Ticks to play although it is paused.
    steps: u32,
    is_closing: bool,
}

impl Orders {
    /// Takes the orders of the standard input. The game closes when it ends: nobody directs it any more.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn listen() -> Self {
        let (send, received) = mpsc::channel();
        // It waits for a line until the program ends.
        thread::spawn(move || {
            let mut input = io::stdin().lock();
            while let Some(order) = next_order(&mut input) {
                if send.send(order).is_err() {
                    return;
                }
            }
        });
        Self { received: Some(received), ..Self::default() }
    }

    /// Obeys what has been received. `describe` says where the game is.
    pub(crate) fn obey(&mut self, mut describe: impl FnMut() -> Value) {
        while let Some(received) = &self.received {
            match received.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.is_closing = true;
                    return;
                }
                Ok(Err(mistake)) => answer(&json!({ "error": mistake })),
                Ok(Ok(Order::Step { ticks })) => {
                    self.is_paused = true;
                    self.steps = self.steps.saturating_add(ticks);
                    // Otherwise the answer comes after the last of them.
                    if self.steps == 0 {
                        self.tell(describe());
                    }
                }
                Ok(Ok(Order::Close {})) => {
                    self.is_closing = true;
                    return;
                }
                Ok(Ok(order)) => {
                    self.is_paused = order == Order::Pause {};
                    self.steps = 0;
                    self.tell(describe());
                }
            }
        }
    }

    /// Notes that a tick was played.
    pub(crate) fn played(&mut self, mut describe: impl FnMut() -> Value) {
        if self.is_stepping() {
            self.steps = self.steps.saturating_sub(1);
            if self.steps == 0 {
                self.tell(describe());
            }
        }
    }

    /// Says where the game is, if somebody directs it.
    pub(crate) fn tell(&self, mut place: Value) {
        if self.received.is_some() {
            if let Value::Object(fields) = &mut place {
                fields.insert("paused".to_string(), json!(self.is_paused));
            }
            answer(&place);
        }
    }

    /// Whether another program directs the game.
    pub(crate) fn are_given(&self) -> bool {
        self.received.is_some()
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.is_paused
    }

    /// Whether a tick has to be played although the game is paused.
    pub(crate) fn is_stepping(&self) -> bool {
        self.steps > 0
    }

    pub(crate) fn is_closing(&self) -> bool {
        self.is_closing
    }
}

/// Who no longer listens also closes the input, which ends the game.
fn answer(line: &Value) {
    #[cfg(not(target_arch = "wasm32"))]
    crate::print(&line.to_string(), 0);
    #[cfg(target_arch = "wasm32")]
    let _unused = line;
}

/// The next order or what is wrong with it, or nothing at the end.
#[cfg(not(target_arch = "wasm32"))]
fn next_order(input: &mut impl BufRead) -> Option<Result<Order, String>> {
    let mut line = Vec::new();
    let read = input.by_ref().take(MAX_LINE_BYTES).read_until(b'\n', &mut line).ok()?;
    (read > 0).then(|| {
        serde_json::from_slice(&line).map_err(|error| {
            format!(
                "{error}; the orders are `pause`, `resume`, `step` with its `ticks`, and `close`"
            )
        })
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_order_is_told_and_the_next_one_is_obeyed() {
        let text = "{\"order\": \"step\", \"ticks\": 3}\n{\"order\": \"jump\"}\nnot json\n\
                    {\"order\": \"step\"}\n{\"order\": \"close\"}";
        let mut input = text.as_bytes();
        let orders: Vec<_> = std::iter::from_fn(|| next_order(&mut input)).collect();
        assert_eq!(orders[0], Ok(Order::Step { ticks: 3 }));
        assert!(orders[1].as_ref().unwrap_err().contains("`pause`"), "{orders:?}");
        assert!(orders[2].is_err());
        assert_eq!(orders[3..], [Ok(Order::Step { ticks: 1 }), Ok(Order::Close {})]);
    }

    #[test]
    fn steps_are_played_while_it_is_paused_and_who_goes_away_closes() {
        let (send, received) = mpsc::channel();
        let mut orders = Orders { received: Some(received), ..Orders::default() };
        let place = || json!({});
        orders.obey(place);
        assert!(!orders.is_paused() && !orders.is_closing());
        send.send(Ok(Order::Step { ticks: 2 })).unwrap();
        orders.obey(place);
        assert!(orders.is_paused() && orders.is_stepping());
        orders.played(place);
        assert!(orders.is_stepping());
        orders.played(place);
        assert!(orders.is_paused() && !orders.is_stepping());
        send.send(Ok(Order::Resume {})).unwrap();
        orders.obey(place);
        assert!(!orders.is_paused());
        drop(send);
        orders.obey(place);
        assert!(orders.is_closing());
    }
}
