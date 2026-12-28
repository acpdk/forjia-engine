# Guarantees: pace

| Guarantee | Tests |
|---|---|
| Pictures stay equally long on any screen, begin as late as is safe, and one that is late does not make the next ones uneven | `pictures_stay_equally_long_on_any_screen`, `without_a_screen_that_holds_them_pictures_go_as_the_clock`, `a_picture_begins_as_late_as_is_safe`, `a_late_picture_does_not_hurry_the_next_ones` |
| Each picture goes on by the same number of ticks, and shows one that has just been played | `a_tick_is_ready_just_before_each_picture` |
| When pictures take too long, fewer pixels are drawn, only if that helps, and they come back when there is time, without going up and down; texts and pixel art keep every pixel | `a_slow_computer_draws_fewer_pixels_and_then_is_in_time`, `the_pixels_come_back_when_there_is_time_for_them`, `a_fast_computer_and_one_slow_picture_change_nothing`, `pixels_are_not_lost_when_something_else_takes_the_time`, `when_a_few_pixels_less_do_not_help_many_less_may`, `it_does_not_go_up_and_down_for_ever`, `a_scene_never_gets_more_than_it_asks_for`, `a_limit_draws_less_than_the_scene_asks_for_and_never_more` |
| `play` says how long each picture took, how old its input was and where the play stuttered, and `measure` says it of a whole play without a window | `a_play_says_how_regular_its_pictures_were_and_where_they_were_late`, `the_time_that_a_game_is_hidden_is_not_a_stutter`, `long_times_are_told_in_longer_steps_and_the_longest_whole`, `measure_draws_every_picture_that_a_play_would_show`, `a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal` |
