# Guarantees

| Guarantee | Tests |
|---|---|
| A character can walk the paths that `find_path` gives, round walls, through doors, up steps and slopes and down where it may fall (exception: E123) | `a_character_walks_the_paths_that_it_finds`, `a_path_goes_round_walls_and_through_a_door_a_little_wider_than_the_character`, `a_path_climbs_what_the_character_can_and_finds_the_ramp_for_the_rest`, `it_only_falls_from_as_high_as_it_may`, `a_path_does_not_go_over_a_hole`, `a_path_does_not_go_down_a_ledge_without_leave`, `a_door_counts_where_it_is_and_what_moves_by_itself_does_not`, `without_a_way_it_goes_as_near_as_it_can` |
| A search for a path ends, however large the level is, and says when it gave up | `a_search_without_end_gives_up` |
