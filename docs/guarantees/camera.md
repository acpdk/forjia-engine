# Guarantees: camera and backdrops

| Guarantee | Tests |
|---|---|
| A camera that follows starts at its entity, in each level too, and stays as far behind as the scene says without jumps | `the_camera_starts_at_the_entity_and_stays_behind_it_as_long_as_asked`, `a_camera_that_is_not_smooth_is_never_behind_and_a_free_box_does_not_move_it`, `a_new_level_starts_with_its_own_camera_at_its_entity` |
| A picture of any shape stays inside the limits | `the_picture_stays_inside_the_limits_whatever_its_shape` |
| In pixel art, an entity that goes at a steady speed stays on the same pixel of the picture, and the level never goes back | `in_pixel_art_neither_the_hero_nor_the_level_shakes` |
| A shake changes nothing but the picture, and a player who turns it off sees none of it | `a_shake_moves_only_the_picture_and_ends`, `the_strongest_shake_is_seen_and_none_is_too_strong`, `capture_shows_the_camera_that_follows_the_backdrops_and_the_shake` |
| The camera and its shake go on from a saved game as if it had never stopped, and a game without them saves nothing more | `a_saved_game_goes_on_with_its_camera_and_its_shake`, `a_game_without_camera_help_has_nothing_new_in_its_save` |
| A backdrop goes by at its speed and covers the picture without holes when it repeats (exception: E197) | `a_backdrop_goes_by_at_its_speed_and_is_at_its_place_when_seen_there`, `a_backdrop_that_repeats_covers_the_picture_without_holes_or_waste`, `a_backdrop_drifts_and_its_copies_keep_their_number`, `capture_shows_the_camera_that_follows_the_backdrops_and_the_shake` |
| A mistake in the camera or in a backdrop is reported with its place and its fix | `says_where_each_mistake_of_the_camera_and_the_backdrops_is` |
