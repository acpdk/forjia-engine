# Guarantees: what a person plays

| Guarantee | Tests |
|---|---|
| What a person played is saved as an input log that plays the same, or as its first part when no log can hold it | `another_program_directs_a_play_and_its_input_log_plays_the_same`, `writes_the_same_frames_that_were_held`, `a_play_that_no_log_can_hold_keeps_its_first_part`, `who_played_alone_is_alone_when_it_is_repeated`, `a_log_says_which_places_are_taken`, `many_spans_cannot_all_be_held_at_once`, `a_log_read_in_order_says_the_same_as_each_of_its_ticks` |
| Another program pauses a play, plays it tick by tick and closes it, also when it goes away without saying so | `another_program_directs_a_play_and_its_input_log_plays_the_same`, `a_wrong_order_is_told_and_the_next_one_is_obeyed`, `steps_are_played_while_it_is_paused_and_who_goes_away_closes` |
| What led to a level that cannot be drawn is saved too | `what_led_to_a_level_that_cannot_be_drawn_is_saved` |
