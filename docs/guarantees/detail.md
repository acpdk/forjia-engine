# Guarantees: the detail of models

| Guarantee | Tests |
|---|---|
| Grass, leaves and other loose thin pieces cover about the same from far as from near, and their light is about the same: at least 80 percent of it | `a_meadow_covers_the_same_from_far`, `thin_leaves_are_as_bright_together_from_far` |
| What is in one piece gets no more corners | `what_is_in_one_piece_gets_no_more_corners` |
| A bush of loose twigs and leaves that touch each other is left with a few hundred triangles from far | `a_bush_has_few_triangles_from_far` |
| A picture counts only the triangles that each model needs at its distance. When they are too many, the models lose as much detail as is needed, and turning the camera does not change it | `a_crowd_counts_only_the_triangles_that_it_needs`, `models_lose_only_the_detail_that_does_not_fit_and_not_when_the_camera_turns` |
| The leaves of a texture that has holes by its opacity do not vanish from far: they cover between 85 and 115 percent of what they cover from near, each where it was | `small_leaves_of_a_texture_are_still_there_from_far`, `each_copy_draws_as_much_as_the_large_one_and_where_it_did`, `there_are_fewer_copies_the_thinner_the_leaves`, `a_copy_with_holes_has_its_own_opacity_and_the_colour_of_its_leaves` |
| A shadow is drawn with the triangles that its shape needs, whatever happens to the texture of the model | `a_shadow_only_has_to_be_right_in_what_it_shows`, `the_shadow_of_a_branch_stays_as_wide`, `each_place_has_what_is_not_seen_to_be_wrong_and_nothing_out_of_sight` |
| A lamp counts only the parts of the models that each of its maps draws, so that a lamp on a large ground does not spoil the rest | `a_lamp_counts_only_the_models_that_each_of_its_maps_sees` |
