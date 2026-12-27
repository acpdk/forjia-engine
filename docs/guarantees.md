# Guarantees

| Guarantee | Tests |
|---|---|
| The same scene and inputs give the same game, in development and final builds | `the_example_inputs_win_with_the_recorded_result`, `both_plays_are_identical` |
| Development builds give the same game, physics included, on Linux x86-64, Linux ARM64, Windows x86-64 and macOS ARM64 | `the_example_inputs_win_with_the_recorded_result` of each example, run on every system by `ci-fast` and `ci-platforms` |
| The physics give the same bits every time, in development and final builds | `a_pile_falls_the_same_way_every_time`, `the_example_inputs_win_with_the_recorded_result` |
| The same rules play in 2D and in 3D | every test in `crates/forja-core/tests/physics.rs` |
| An entity marked `fast` does not cross a thin fixed wall up to 400 metres per second, nor another thing up to 150 | `a_fast_thing_does_not_cross_a_thin_wall_or_another_thing` |
| Physics given a value that cannot be simulated stop with the name of the entity | `values_that_cannot_be_simulated_say_who_has_them` |
| The largest and heaviest entities do not break the physics, and `check` refuses a scene with too many inside each other | `the_largest_and_heaviest_things_do_not_break_the_physics`, `refuses_too_many_entities_inside_each_other` |
| An entity that rests does not begin to touch again when the rules change it | `changing_a_resting_thing_does_not_make_it_touch_again` |
| State that survives from one play to the next is found, with its tick | `finds_the_tick_where_hidden_state_leaks_in`, `finds_an_ending_that_depends_on_the_play_before` |
| Rules that panic or overflow give an answer, the same in both builds | `rules_that_panic_or_overflow_still_give_an_answer` |
| A mistake in a file never stops the program: it is reported with its place and its fix | `says_where_each_mistake_is`, `rejects_duplicates_unknown_fields_and_trailing_text` |
| A button or trigger pressed and released within a tick counts for one tick | `a_trigger_pulled_and_released_within_a_tick_counts_for_one_tick`, `a_press_shorter_than_a_tick_counts_for_exactly_one_tick` |
| A device that is unplugged leaves nothing held, and one at rest does not hide another | `a_pedal_at_rest_never_hides_another_device`, `virtual_wheels_gamepads_and_joysticks_move_the_game_and_leave_nothing_held` |
| The rules cannot ask for more force than the player allows | `no_rule_can_ask_for_more_than_the_player_allows` |
| A force of a wheel is only given for half a second at a time (exceptions: E13), and when the game ends | `a_force_is_renewed_before_it_ends_and_stops_once`, `the_gamepad_shakes_near_the_guard_and_stops_when_the_game_ends` |
| Every force reaches a wheel that Linux simulates, with the level and direction of SDL's convention, and is stopped | `a_wheel_is_recognised_steers_and_receives_every_force` |
| A binding to a control that does not exist is reported with its place | `says_which_controls_do_not_exist`, `checks_bindings`, `refuses_repeated_names_and_too_many_controls` |
| `play` works in a real window with the keyboard, and answers when Escape or the system ends it | `a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal` |
| A sound is heard as recorded, from the first frame mixed after its event | `a_sound_is_heard_bit_by_bit_from_the_first_frame` |
| The mix never clips, and the sound thread never asks for memory while mixing | `too_many_loud_sounds_neither_clip_nor_ask_for_memory`, `leaves_a_normal_mix_alone_and_never_passes_the_ceiling` |
| Music repeats without a gap | `music_repeats_without_a_gap` |
| An audio file that cannot be played is reported with its place | `a_file_that_cannot_be_played_is_reported_with_its_place`, `says_what_is_wrong_with_each_sound` |
| `play` goes on without speakers and says so | `a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal` |
| `listen` saves what the player hears, without speakers | `listen_saves_what_the_player_hears` |
| A long stop does not make the game run faster afterwards | `a_long_stop_does_not_speed_the_game_up` |
| Above a limit the answer is a clear error | `stops_above_the_entity_limit`, `checks_input_logs`, `limits_how_much_it_reports_and_quotes`, `refuses_a_log_that_would_take_too_long`, `refuses_sizes_outside_the_limit` |
| Items are drawn turned and with their shape | `turns_items_counter_clockwise`, `balls_and_capsules_are_round`, `light_follows_a_turned_box`, `boxes_and_balls_share_a_picture`, `a_ball_shows_its_front_from_above_and_below`, `turns_around_x_then_y_then_z_of_the_level` |
| The same frame gives the same picture on the same graphics device | `the_same_frame_gives_the_same_picture` |

Not tested: a real wheel, gamepad or joystick (E8), so the side a real wheel turns to; real speakers (E16); a sound that starts at the very moment another ends with every voice busy; the close button of the window; a real graphics card and equal pictures on two systems (E2); phones (E31); a window on Windows and macOS (E32); final builds outside Linux x86-64 (E35);
a value read from the computer and kept while the program runs (E6).
