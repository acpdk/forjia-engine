# Guarantees

| Guarantee | Tests |
|---|---|
| The same scene and inputs give the same game, in development and final builds | `the_example_inputs_win_with_the_recorded_result`, `both_plays_are_identical` |
| State that survives from one play to the next is found, with its tick | `finds_the_tick_where_hidden_state_leaks_in`, `finds_an_ending_that_depends_on_the_play_before` |
| Rules that panic or overflow give an answer, the same in both builds | `rules_that_panic_or_overflow_still_give_an_answer` |
| A mistake in a file never stops the program: it is reported with its place and its fix | `says_where_each_mistake_is`, `rejects_duplicates_unknown_fields_and_trailing_text` |
| Above a limit the answer is a clear error | `stops_above_the_entity_limit`, `checks_input_logs`, `limits_how_much_it_reports_and_quotes`, `refuses_a_log_that_would_take_too_long`, `refuses_sizes_outside_the_limit` |
| The same frame gives the same picture on the same graphics device | `the_same_frame_gives_the_same_picture` |

Not tested: the same game on Windows, macOS and ARM (E1); a real graphics card (E2);
a value read from the computer and kept while the program runs (E6).
