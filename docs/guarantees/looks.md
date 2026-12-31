# Guarantees: looks

| Guarantee | Tests |
|---|---|
| A game does not wait for effects that its scene does not name, and those it names do not stop the picture later | `effects_are_prepared_when_a_scene_asks_for_them_or_says_that_it_will`, `says_which_effects_the_rules_turned_on_without_the_scene_saying_so` |
| An exposure that follows the light is the same with any number of pictures per second, stays between its limits, and one picture alone is already used to its light | `the_exposure_follows_the_time_of_the_game_and_not_the_number_of_pictures`, `dark_and_bright_places_come_near_a_middle_grey_and_no_further_than_asked`, `the_first_picture_of_a_level_or_after_going_back_is_already_used_to_its_light` |
| A small lamp or a small dark corner does not change that exposure | `a_small_lamp_and_a_small_dark_corner_do_not_change_the_exposure` |
| Models prepare nothing for the light that bounces in a level that never turns it on | `a_model_stops_the_light_as_its_shape_does_and_gives_its_own` |
| When something changes, the light that bounces goes evenly to the one of a picture alone, which takes as long at any rate of pictures | `the_light_goes_little_by_little_to_the_one_of_a_picture_alone`, `a_round_takes_as_long_at_any_rate_and_no_picture_has_much_of_it`, `a_ramp_is_even_and_ends_at_the_new_light` |
| The shadows of what does not move are the same whether they are kept or drawn again, and change at once when it moves | `the_shadows_of_what_is_still_are_the_same_as_when_all_are_drawn_again`, `the_shadows_stay_the_same_while_the_camera_moves`, `what_stays_becomes_still_and_what_moves_stops_being_it_at_once` |
| Work shared between the cores of the processor gives the same, in the same order | `work_in_parallel_keeps_its_order` |
| Flames are the same on every computer, climb without a jump, and never look pink | `flames_are_the_same_on_every_computer`, `flames_climb_end_before_the_top_and_go_on_without_a_jump`, `a_fire_is_yellow_and_orange_by_day_and_by_night` |
| Particles that fill the picture look almost the same with a quarter of the pixels | `large_particles_look_the_same_with_fewer_pixels` |
| In a flat level, what is opaque of the drawings and tiles that block light stops the one of each lamp that asks for it, in pixel art and in high resolution, and they are lit themselves | `a_drawing_stops_the_light_of_a_lamp_and_is_lit_itself`, `only_what_is_opaque_and_blocks_light_stops_it`, `the_tiles_of_a_map_stop_the_light_and_its_holes_do_not`, `the_edge_of_a_shadow_is_softer_the_farther_it_is_from_what_casts_it`, `the_light_goes_up_to_the_nearest_edge_that_looks_at_the_lamp` |
| `check` says why the shadows of a flat level are not seen | `says_why_the_shadows_of_a_flat_level_are_not_seen` |
| Natural colours are the ones of a real chart of 24 in the light and in the shadow, and strong light gets white little by little: fire is not pink and the sky stays blue | `natural_colours_are_the_ones_of_a_chart_in_the_light_and_in_the_shadow`, `strong_natural_light_gets_white_little_by_little_and_the_sky_stays_blue` |
| Pixel art keeps its vivid colours, and the rest has natural ones, unless the scene asks for others | `pixel_art_has_vivid_colours_and_the_rest_natural_ones` |
| With `look.focus`, the shadow on what matters is as soft as the real sun, or a lamp of that size, leaves it, and it changes nothing without it nor in pixel art | `the_shadow_of_what_matters_is_as_soft_as_the_real_sun_leaves_it`, `a_lamp_leaves_a_shadow_as_soft_as_it_is_large`, `nothing_changes_without_what_matters_nor_in_pixel_art` |
| What matters takes the finest map of the sun only when it is finer so, and its shadows do not shake when several things move apart | `what_matters_has_the_finest_map_and_the_second_one_begins_nearer`, `the_ball_around_what_matters_has_all_and_grows_in_steps` |
| The rules say what matters by its name, and are told of one that is not in the level | `what_matters_is_found_by_its_name_and_one_that_is_missing_is_said` |
