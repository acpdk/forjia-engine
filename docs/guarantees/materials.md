# Guarantees: materials

| Guarantee | Tests |
|---|---|
| The images of a material are read as colours or as plain numbers, also beside those of a model | `a_material_reads_its_images_on_shapes_and_as_colours_or_numbers`, `a_material_joins_its_images_with_those_of_the_model` |
| An image of a material repeats beyond its edges, and may be PNG or JPEG | `an_image_of_a_material_repeats_beyond_its_edges`, `says_which_image_of_a_material_is_wrong` |
| Compressing the images of a material changes no colour nor number by more than one step of 255 | `squeezed_images_of_a_material_change_by_one_at_most`, `large_images_of_a_material_are_still_themselves` |
| `check` says the line of a mistake in the material of a game, without a graphics card | `says_the_line_of_each_mistake`, `says_which_material_is_wrong_and_in_which_line` |
| A material that changes nothing looks like the plain shape or model | `a_material_that_changes_nothing_looks_like_a_plain_shape`, `a_material_that_changes_nothing_leaves_the_model_as_it_is` |
| A shape whose material is missing is drawn plain, and wrong numbers from the rules are ignored | `a_thing_whose_material_is_not_loaded_is_drawn_plain`, `each_thing_has_its_own_numbers` |
| A material moves corners no further than it says, with their light, their shadow and no trail | `a_material_moves_corners_of_shapes_and_models_as_far_as_it_says`, `a_bent_surface_looks_where_it_leans`, `the_shadow_of_what_bends_with_the_time_goes_with_it`, `what_bends_leaves_no_trail_in_joined_pictures` |
| A material moves each corner once, and those of something large are closer near the camera if it asks | `each_corner_of_a_side_is_moved_once_and_stays_in_its_place`, `the_corners_of_something_large_are_close_together_only_near_the_camera` |
| A material that takes light as the game says is the same as a real one if it says the same, with the sun, lamps and many lamps, and may light the shadow and the side that looks away | `a_material_that_takes_light_as_a_real_surface_looks_the_same`, `a_material_says_what_light_does_in_the_shadow_and_on_the_other_side`, `a_mistake_in_the_light_of_a_material_is_said` |
| A material sees what is behind it: how far it is, other things of its kind, and nothing in front | `a_pane_shows_what_is_behind_it_and_another_pane_too`, `a_material_knows_how_far_what_is_behind_is`, `a_pane_hides_nothing_in_front_of_it`, `a_shiny_one_reflects_the_picture_and_goes_with_all_that_a_scene_may_turn_on` |
| A material may say how much it reflects to the camera | `a_material_may_say_how_much_it_reflects` |
| A film changes the whole picture, the next one what it left, and one that is missing nothing | `a_film_goes_over_the_whole_picture_and_the_next_one_over_it` |
| A material reads the numbers that the rules keep in each place of its own thing, 0 where there are none | `each_thing_shows_its_own_grid`, `a_grid_changes_little_by_little_and_does_not_mix_its_sides`, `what_a_grid_lacks_is_0`, `a_grid_keeps_what_each_cell_is_given_and_nothing_outside`, `a_grid_has_an_end_also_in_a_saved_game` |
| What fills a box hides more the deeper it is, only what is behind it, turns with its box, and has the light and the shadows that get there | `what_fills_a_box_hides_more_the_deeper_it_is_and_nothing_in_front`, `it_shows_the_grid_of_each_place_and_its_own_light`, `light_gets_lost_inside_and_a_wall_leaves_a_shadow_there`, `says_what_is_wrong_in_what_fills` |
| The smoke of `examples/smoke` takes the shape of the rooms, none is lost, and the rules know what it hides | `it_leaves_a_room_only_through_its_door_and_none_is_lost`, `it_hides_what_is_behind_until_it_ends` |
| The water of `examples/water` shows its ground, loses light with its depth and moves | `the_water_of_the_examples_shows_its_ground_loses_light_and_moves` |
| A cloth takes a material, with holes and its size, and that of `examples/cloth` makes satin, velvet and a thin curtain | `a_material_makes_holes_in_a_cloth_and_knows_its_size`, `the_cloth_of_the_examples_looks_like_satin_velvet_and_a_thin_curtain` |
| The examples of `examples/` have no mistakes | `the_examples_have_no_mistakes` |
| An image read with its gradient, also inside an `if`, is as sharp as without | `an_image_read_with_its_gradient_is_as_sharp_as_without` |
| The material of `examples/untiled` hides that an image repeats, and whole steps keep tiles in line | `an_image_of_the_untiled_example_is_not_seen_to_repeat`, `whole_steps_of_the_untiled_example_keep_tiles_in_line` |
| The rules make a hairstyle of locks: each one goes where it is combed and falls where it is not tied, hairs grow around them, and those of `examples/hair` fall as they should | `a_lock_of_the_game_goes_where_it_is_combed_and_falls_where_it_is_not_tied`, `hairs_grow_around_the_locks_of_the_game_and_follow_those_of_one_group`, `the_parted_one_falls_to_both_sides_and_not_on_the_face`, `a_ponytail_goes_through_its_band_and_hangs_behind` |
