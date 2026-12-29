# Guarantees: pace

| Guarantee | Tests |
|---|---|
| Pictures stay equally long on any screen, begin as late as is safe, and one that is late does not make the next ones uneven | `pictures_stay_equally_long_on_any_screen`, `without_a_screen_that_holds_them_pictures_go_as_the_clock`, `a_picture_begins_as_late_as_is_safe`, `a_late_picture_does_not_hurry_the_next_ones` |
| Each picture goes on by the same number of ticks, and shows one that has just been played | `a_tick_is_ready_just_before_each_picture` |
| `play` says how long each picture took, how old its input was and where the play stuttered, and `measure` says it of a whole play without a window | `a_play_says_how_regular_its_pictures_were_and_where_they_were_late`, `the_time_that_a_game_is_hidden_is_not_a_stutter`, `long_times_are_told_in_longer_steps_and_the_longest_whole`, `measure_draws_every_picture_that_a_play_would_show`, `a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal` |
