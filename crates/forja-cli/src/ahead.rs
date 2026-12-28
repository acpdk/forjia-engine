use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use forja_assets::in_the_background;
use forja_render::Art;

/// Most memory of the levels that wait to be entered. A larger one loads when the game enters it.
const MAX_BYTES: usize = 512 * 1024 * 1024;

/// Loads the levels that the game may enter next in one thread, while the present one is played.
pub(crate) struct Ahead(Arc<Shared>);

#[derive(Default)]
struct Shared {
    levels: Mutex<Levels>,
    changed: Condvar,
    /// Whether the game is stopped until the level that is being loaded is ready.
    is_urgent: Arc<AtomicBool>,
}

#[derive(Default)]
struct Levels {
    /// Those that the present level leads to.
    next: BTreeSet<String>,
    waiting: VecDeque<String>,
    loading: Option<String>,
    ready: BTreeMap<String, Art>,
    is_closed: bool,
}

impl Ahead {
    /// `load` gives what a level draws, or nothing if it has a mistake, which is told on entering it.
    pub(crate) fn start(load: impl Fn(&str) -> Option<Art> + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let source = Arc::clone(&shared);
        // Without the thread nothing is ever ready, and levels load when the game enters them.
        drop(thread::Builder::new().spawn(move || {
            forja_platform::yield_to_other_threads();
            while let Some(level) = source.take() {
                let work = || in_the_background(&source.is_urgent, || load(&level));
                let art = catch_unwind(AssertUnwindSafe(work)).ok().flatten();
                source.finish(level, art);
            }
        }));
        Self(shared)
    }

    /// Loads the levels of `next`, and forgets the others.
    pub(crate) fn prepare(&self, next: &BTreeSet<String>) {
        let mut levels = self.0.lock();
        levels.ready.retain(|level, _| next.contains(level));
        let is_new = |level: &&String| {
            !levels.ready.contains_key(*level) && levels.loading.as_ref() != Some(level)
        };
        levels.waiting = next.iter().filter(is_new).cloned().collect();
        levels.next.clone_from(next);
        self.0.changed.notify_all();
    }

    /// What `level` draws, if it is ready or being loaded. The others stop waiting to be loaded.
    pub(crate) fn take(&self, level: &str) -> Option<Art> {
        let mut levels = self.0.lock();
        levels.waiting.clear();
        while levels.loading.as_deref() == Some(level) {
            self.0.is_urgent.store(true, Ordering::Relaxed);
            levels = self.0.changed.wait(levels).unwrap_or_else(PoisonError::into_inner);
        }
        self.0.is_urgent.store(false, Ordering::Relaxed);
        levels.ready.remove(level)
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.0.lock().is_closed = true;
        self.0.changed.notify_all();
    }
}

impl Shared {
    /// Waits for a level to load; nothing once the game ends.
    fn take(&self) -> Option<String> {
        let mut levels = self.lock();
        while !levels.is_closed {
            if let Some(level) = levels.waiting.pop_front() {
                levels.loading = Some(level.clone());
                return Some(level);
            }
            levels = self.changed.wait(levels).unwrap_or_else(PoisonError::into_inner);
        }
        None
    }

    fn finish(&self, level: String, art: Option<Art>) {
        let mut levels = self.lock();
        levels.loading = None;
        let bytes = levels.ready.values().chain(&art).map(Art::bytes);
        let fits = bytes.fold(0, usize::saturating_add) <= MAX_BYTES;
        // Somebody may wait for this one, however large it is.
        let is_wanted =
            (levels.next.contains(&level) && fits) || self.is_urgent.load(Ordering::Relaxed);
        if let Some(art) = art.filter(|_| is_wanted) {
            levels.ready.insert(level, art);
        }
        self.changed.notify_all();
    }

    /// The levels are always whole, so a thread that panicked cannot have left them half written.
    fn lock(&self) -> MutexGuard<'_, Levels> {
        self.levels.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use forja_assets::Texture;
    use forja_render::SheetArt;
    use forja_schema::Sheet;

    use super::*;

    fn art(bytes: usize) -> Art {
        let image = Texture { width: 1, height: 1, rgba: vec![0; bytes] };
        let sheet: Sheet = serde_json::from_value(
            serde_json::json!({ "image": "a.png", "cell": [1, 1], "animations": {} }),
        )
        .unwrap();
        let sheet = SheetArt { sheet, image, relief: None };
        Art { sheets: [("a".to_string(), sheet)].into(), ..Art::default() }
    }

    #[test]
    fn the_next_levels_load_while_the_present_one_is_played() {
        let (tell, loaded) = channel();
        let ahead = Ahead::start(move |level| {
            tell.send(level.to_string()).unwrap();
            assert!(level != "broken", "a panic stops nobody");
            let bytes = if level == "vast" { MAX_BYTES + 4 } else { 4 };
            (level != "wrong").then(|| art(bytes))
        });
        let next = |levels: &[&str]| levels.iter().map(ToString::to_string).collect();
        ahead.prepare(&next(&["broken", "cave", "tower", "wrong"]));
        let order: Vec<_> = (0..4).map(|_| loaded.recv().unwrap()).collect();
        assert_eq!(order, ["broken", "cave", "tower", "wrong"]);
        assert!(["broken", "wrong", "other"].iter().all(|level| ahead.take(level).is_none()));
        // Nothing of the levels that can no longer be the next one stays.
        ahead.prepare(&next(&["tower", "vast", "well"]));
        assert_eq!([loaded.recv().unwrap(), loaded.recv().unwrap()], ["vast", "well"]);
        assert!(ahead.take("well").is_some());
        assert!(ahead.take("cave").is_none(), "forgotten");
        assert!(ahead.take("vast").is_none(), "too large to wait in memory");
        assert!(ahead.take("tower").is_some() && ahead.take("tower").is_none());
    }

    #[test]
    fn a_level_entered_while_it_loads_is_waited_for() {
        let (tell, loaded) = channel();
        let (enter, entered) = channel();
        let ahead = Ahead::start(move |_| {
            tell.send(()).unwrap();
            entered.recv().unwrap();
            Some(art(MAX_BYTES + 4))
        });
        ahead.prepare(&["cave".to_string()].into());
        loaded.recv().unwrap();
        let is_urgent = Arc::clone(&ahead.0.is_urgent);
        let player = thread::spawn(move || {
            while !is_urgent.load(Ordering::Relaxed) {
                thread::yield_now();
            }
            enter.send(()).unwrap();
        });
        assert!(ahead.take("cave").is_some(), "with every core, and however large it is");
        player.join().unwrap();
    }
}
