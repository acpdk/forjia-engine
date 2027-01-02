# Guarantees: what a person plays

| Guarantee | Tests |
|---|---|
| What a person played is saved as an input log that plays the same, or as its first part when no log can hold it | `another_program_directs_a_play_and_its_input_log_plays_the_same`, `writes_the_same_frames_that_were_held`, `a_play_that_no_log_can_hold_keeps_its_first_part`, `who_played_alone_is_alone_when_it_is_repeated`, `a_log_says_which_places_are_taken`, `many_spans_cannot_all_be_held_at_once`, `a_log_read_in_order_says_the_same_as_each_of_its_ticks` |
| Another program pauses a play, plays it tick by tick and closes it, also when it goes away without saying so | `another_program_directs_a_play_and_its_input_log_plays_the_same`, `a_wrong_order_is_told_and_the_next_one_is_obeyed`, `steps_are_played_while_it_is_paused_and_who_goes_away_closes` |
| What led to a level that cannot be drawn is saved too | `what_led_to_a_level_that_cannot_be_drawn_is_saved` |
| A click on a play that another program paused says which entities are there, those seen first before the others | `a_click_on_a_paused_game_says_what_is_there`, `says_what_is_under_the_click_from_the_nearest_and_where`, `a_turned_thing_is_where_it_is_seen`, `what_is_seen_goes_before_what_is_near`, `a_thing_beside_the_click_is_not_there_however_its_sides_are`, `what_is_far_from_an_eye_is_nearer_to_the_middle`, `the_bars_have_nothing_and_the_picture_is_between_them`, `only_the_first_things_are_told` |
