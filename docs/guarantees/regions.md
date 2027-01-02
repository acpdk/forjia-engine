# Guarantees: huge maps

| Guarantee | Tests |
|---|---|
| Of a huge map only the regions near the player are in the game, and who arrives from far finds the floor (exception: E603) | `only_the_regions_near_the_player_are_there`, `who_arrives_from_far_finds_the_floor`, `a_large_map_is_checked_played_and_seen_by_its_regions` |
| A region comes back as it was left, and what goes from one to another is never twice nor lost, if the rules never use an id again | `a_region_comes_back_as_it_was_left`, `what_goes_to_another_region_is_never_twice_nor_lost`, `what_is_on_the_edge_of_its_region_stays_in_it`, `a_thing_that_fell_into_place_is_not_kept_but_one_that_was_pushed_is`, `who_wears_a_cloth_is_in_the_same_region`, `a_cape_stays_with_who_wears_it_when_their_region_goes_away`, `who_follows_the_player_out_of_the_map_is_not_lost`, `a_thing_of_no_region_never_goes_away_and_a_copy_of_the_game_goes_on_as_it` |
| A game with regions repeats, and goes on from a save | `a_game_with_regions_repeats_and_goes_on_from_a_save`, `a_level_starts_with_its_regions_as_their_files_say`, `a_save_made_where_no_region_is_keeps_when_the_level_started` |
| A mistake in a region is reported with its file, and a map with too many entities, tiles that collide, or cloths at once is refused | `says_where_each_mistake_of_the_regions_is`, `a_region_is_checked_with_the_names_of_its_scene`, `counts_the_most_entities_that_are_there_at_once`, `counts_the_tiles_that_collide_and_the_cloths_that_are_there_at_once` |
| A game with a `Game::SIGHT`, whose players are in different places, is refused if its scene has regions | `a_game_whose_players_are_far_from_each_other_has_no_regions` |
