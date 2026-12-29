//! A second play in another thread. It repeats what the player did, so the real one never waits to be
//! copied, and from there it goes on `horizon` ticks as if the player kept holding the same.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{Scope, ScopedJoinHandle};
use std::time::{Duration, Instant};

use forja_core::{Input, Levels, Simulation};
use forja_schema::InputFrame;

use crate::game::Yard;

/// Fewest ticks between two guesses, unless a button changes.
const PATIENCE: u64 = 10;

#[derive(Default, Debug)]
pub struct Work {
    pub busy: Duration,
    pub forks: u64,
    pub fork_time: Duration,
    pub longest_fork: Duration,
    /// Ticks played by the one that repeats, and by those that guess.
    pub followed: u64,
    pub guessed: u64,
    /// Most ticks that the one that repeats was behind the real one.
    pub most_behind: u64,
    /// For each real tick, how far the guess went when it came.
    pub leads: Vec<u64>,
}

pub fn start<'s, 'e>(
    scope: &'s Scope<'s, 'e>,
    levels: Levels<'e>,
    horizon: u64,
    patient: bool,
) -> (Sender<InputFrame>, ScopedJoinHandle<'s, Work>) {
    let (tell, told) = channel();
    (tell, scope.spawn(move || run(levels, horizon, patient, &told)))
}

fn run(levels: Levels<'_>, horizon: u64, patient: bool, told: &Receiver<InputFrame>) -> Work {
    forja_pieces::set_oracle_thread();
    let mut work = Work::default();
    let mut follower = Simulation::new(&Yard, levels);
    let mut ahead: Option<Simulation<'_, Yard>> = None;
    let mut held = InputFrame::default();
    let mut next = None;
    // The guess goes on from an input that is no longer held, and when it began.
    let (mut is_stale, mut began) = (false, 0);
    'play: loop {
        let Some(frame) = next.take().or_else(|| told.recv().ok()) else { break };
        let start = Instant::now();
        let mut frame = Some(frame);
        let mut behind = 0;
        while let Some(it) = frame {
            work.leads.push(ahead.as_ref().map_or(0, |a| {
                a.world().tick().saturating_sub(follower.world().tick())
            }));
            if it != held {
                // A stick changes a little in every tick: to start again each time would never get far.
                // A wrong guess does no harm, so it goes on for a while.
                is_stale = true;
                if it.actions != held.actions || !patient {
                    ahead = None;
                }
                held = it;
            }
            follower.step(&Input::from(&held));
            work.followed += 1;
            behind += 1;
            frame = told.try_recv().ok();
        }
        work.most_behind = work.most_behind.max(behind);
        if is_stale && follower.world().tick() >= began + PATIENCE {
            ahead = None;
        }
        if horizon > 0 {
            let input = Input::from(&held);
            let guess = ahead.get_or_insert_with(|| {
                let start = Instant::now();
                (is_stale, began) = (false, follower.world().tick());
                let fork = follower.fork();
                work.forks += 1;
                work.fork_time += start.elapsed();
                work.longest_fork = work.longest_fork.max(start.elapsed());
                fork
            });
            while guess.world().tick() < follower.world().tick() + horizon {
                guess.step(&input);
                work.guessed += 1;
                if let Ok(frame) = told.try_recv() {
                    next = Some(frame);
                    work.busy += start.elapsed();
                    continue 'play;
                }
            }
        }
        work.busy += start.elapsed();
    }
    work
}
