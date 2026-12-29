# Guarantees: promises

| Guarantee | Tests |
|---|---|
| A rule that breaks for one tick is found in that tick, even when the game ends well | `finds_the_tick_of_each_mistake_that_the_end_does_not_show`, `run_checks_in_every_tick_what_the_game_promises` |
| Rules that keep their promises are never accused, also when the level changes | `right_rules_keep_every_promise_also_in_the_next_level` |
| A promise that checked nothing says so | `says_which_promises_checked_nothing` |
