# Guarantees: menus

| Guarantee | Tests |
|---|---|
| A menu is played from the inputs, and nothing else moves while it is open | `a_menu_is_played_from_the_inputs_and_tells_the_rules_what_was_chosen`, `the_entries_go_round_and_the_player_may_go_back`, `a_game_saved_in_a_menu_goes_on_in_it`, `rules_cannot_open_a_menu_that_is_not_there`, `a_menu_that_nobody_could_close_is_a_mistake`, `a_menu_that_the_rules_empty_closes_alone`, `a_menu_opened_while_leaving_the_level_stops_nothing` |
| The answers and the picture show the open menu | `a_menu_is_seen_in_the_answer_and_in_the_picture`, `a_background_goes_around_the_lines_from_any_place`, `a_panel_covers_its_pixels_whole_and_hides_as_much_as_it_says`, `the_lines_of_a_menu_go_down_from_any_place`, `says_where_each_mistake_of_a_menu_is` |
| A bot chooses in a menu, and the input log of what it did chooses the same | `a_bot_chooses_in_a_menu_and_its_input_log_too` |
