# Guarantees: tiles

| Guarantee | Tests |
|---|---|
| Rules change single tiles, and what rests on them, touches them or looks for them notices, without disturbing the rest | `rules_open_and_close_single_tiles_under_what_rests`, `a_change_of_tiles_does_not_make_what_rests_touch_again`, `a_map_of_many_parts_is_one_thing`, `the_rules_find_a_tile_by_its_place` |
| Changed tiles are saved, and a game that goes on from there plays the same | `the_tiles_that_the_rules_change_are_saved`, `a_game_that_goes_on_stands_on_the_tiles_it_had`, `is_read_as_it_was_written_and_never_out_of_order`, `a_change_is_kept_until_the_tile_is_the_first_one_again` |
| Changed tiles are drawn as if the map had always been so, each entity with its own | `a_changed_tile_is_drawn_as_if_the_map_had_always_been_so` |
| Ground gets the borders that its neighbours leave free, also in drawings of high resolution | `ground_gets_its_borders_from_its_neighbours` |
| Platforms are crossed from below and hold what comes from above at any speed, and nothing trips on them | `what_jumps_from_below_crosses_a_platform_and_stands_on_it`, `a_jump_that_is_too_low_falls_back_through_the_platform`, `nothing_falls_through_a_platform_at_any_speed`, `what_drops_falls_through_and_the_floor_still_stops_it`, `a_platform_does_not_stop_what_goes_along_under_its_top`, `nothing_trips_between_platforms_and_solid_tiles`, `a_pile_stays_on_a_platform_and_a_lift_carries_what_it_has`, `a_ray_only_finds_a_platform_from_above`, `a_character_stands_on_a_platform_that_the_rules_put_under_it` |
| A mistake in a tile, a platform or a border says where it is and why | `says_why_a_tile_cannot_change`, `a_tile_that_cannot_change_says_why`, `says_where_each_mistake_of_a_sprite_or_a_map_is`, `says_which_image_is_wrong_and_why` |
