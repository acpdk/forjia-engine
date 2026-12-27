# Guarantees

| Guarantee | Tests |
|---|---|
| The same scene and inputs give the same game, in development and final builds | `the_example_inputs_win_with_the_recorded_result`, `both_plays_are_identical` |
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
| A long stop does not make the game run faster afterwards | `a_long_stop_does_not_speed_the_game_up` |
| Above a limit the answer is a clear error | `stops_above_the_entity_limit`, `checks_input_logs`, `limits_how_much_it_reports_and_quotes`, `refuses_a_log_that_would_take_too_long`, `refuses_sizes_outside_the_limit` |
| A damaged or hostile model never stops the program, and above a limit it is refused | `random_damage_never_panics`, `absurd_values_never_panic`, `refuses_damaged_data`, `stops_at_its_limits_before_using_the_memory` |
| A scene cannot open a model outside its folder, and a model cannot open another file | `only_opens_files_inside_the_folder`, `refuses_what_it_cannot_show_right` |
| A mistake in a model is reported with its name in the scene, and what the engine leaves out is listed | `check_describes_each_model_and_says_which_file_is_wrong`, `says_what_it_leaves_out` |
| A model never changes how the game plays | `check_describes_each_model_and_says_which_file_is_wrong` |
| The same frame gives the same picture on the same graphics device | `the_same_frame_gives_the_same_picture` |

Not tested: a real wheel, gamepad or joystick (E8), so the side a real wheel turns to; the close button of the window; the same game on Windows, macOS and ARM (E1); a real graphics card (E2);
a value read from the computer and kept while the program runs (E6).
