use crate::Diagnostic;
use crate::Scene;
use crate::scene::check_name;

/// Most levels that one goes to, and that a whole game has.
pub const MAX_LEVELS: usize = 100;

impl Scene {
    pub(crate) fn check_levels(&self, found: &mut Vec<Diagnostic>) {
        if self.levels.len() > MAX_LEVELS {
            found.push(Diagnostic::new(
                "too_many_levels",
                "levels",
                format!("{} levels, the limit is {MAX_LEVELS}", self.levels.len()),
                "Name only those that the rules enter from this one.",
            ));
            return;
        }
        for level in &self.levels {
            check_name("levels", level, found);
        }
    }
}
