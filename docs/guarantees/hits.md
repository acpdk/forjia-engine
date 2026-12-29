# Guarantees: hits

| Guarantee | Tests |
|---|---|
| `Game::after_physics` learns of a hit in the tick that shows it, one before `Game::step`, in 2D and in 3D, and plays the same every time | `a_hit_is_reported_in_the_tick_that_shows_it` |
| `Game::after_physics` can enter another level | `a_level_can_be_entered_right_after_a_hit` |
