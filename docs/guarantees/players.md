# Guarantees: several players

| Guarantee | Tests |
|---|---|
| Each player sees the game in their own way, and the game does not change by it | `each_player_sees_the_game_from_their_place_and_it_goes_on_the_same` |
| The rules read what each player does by number, an input log says it for each of them, and one who is not in the game does nothing | `each_player_does_what_the_input_log_says_of_them`, `a_player_who_is_not_in_the_game_does_nothing` |
| A fork of a game goes on exactly as the original, physics included, and neither changes the other; `verify` finds a state whose copy loses something | `a_fork_goes_on_alone_and_the_original_stays`, `finds_what_a_copy_of_the_state_loses`, `a_pile_falls_the_same_way_every_time`, `the_tiles_that_the_rules_change_are_saved` |
