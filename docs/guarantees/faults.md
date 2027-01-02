# Guarantees: faults of the physics

| Guarantee | Tests |
|---|---|
| `run --physics` tells what appears inside another thing, is pressed into it, falls out of the level or trembles | `says_what_appears_inside_another_thing`, `says_what_is_pressed_into_another_thing`, `says_once_what_falls_out_of_the_level`, `says_what_trembles_in_its_place` |
| It says nothing of a wall that stands, a ball that bounces, a wheel that turns in its place a thing that breaks or one that goes up through a platform | `says_nothing_of_what_moves_and_rests_as_it_should`, `says_nothing_of_what_goes_up_through_a_platform_and_rests_on_tiles` |
| It changes neither the game nor the exit code | `run_tells_what_is_wrong_in_the_physics_and_ends_as_it_would_without_it` |
