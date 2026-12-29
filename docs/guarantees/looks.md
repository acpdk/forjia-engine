# Guarantees: looks

| Guarantee | Tests |
|---|---|
| A game does not wait for effects that its scene does not name, and those it names do not stop the picture later | `effects_are_prepared_when_a_scene_asks_for_them_or_says_that_it_will`, `says_which_effects_the_rules_turned_on_without_the_scene_saying_so` |
| Models prepare nothing for the light that bounces in a level that never turns it on | `a_model_stops_the_light_as_its_shape_does_and_gives_its_own` |
| When something changes, the light that bounces goes evenly to the one of a picture alone, which takes as long at any rate of pictures | `the_light_goes_little_by_little_to_the_one_of_a_picture_alone`, `a_round_takes_as_long_at_any_rate_and_no_picture_has_much_of_it`, `a_ramp_is_even_and_ends_at_the_new_light` |
| The shadows of what does not move are the same whether they are kept or drawn again, and change at once when it moves | `the_shadows_of_what_is_still_are_the_same_as_when_all_are_drawn_again`, `the_shadows_stay_the_same_while_the_camera_moves`, `what_stays_becomes_still_and_what_moves_stops_being_it_at_once` |
| The edge of a shadow of the sun is softer the farther what casts it is, as wide as the real one, and does not change when the camera moves | `the_edge_of_a_shadow_is_softer_the_farther_what_casts_it_is`, `soft_edges_do_not_shake_when_the_camera_moves` |
| The sun hardly gets into a closed house with thin walls, and no surface shades itself | `little_sun_gets_into_a_closed_house_with_thin_walls`, `a_surface_does_not_shade_itself`, `a_lamp_does_not_make_a_surface_shade_itself_nor_show_the_sides_of_its_maps` |
| Work shared between the cores of the processor gives the same, in the same order | `work_in_parallel_keeps_its_order` |
