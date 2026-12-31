# Guarantees: light under the surface

| Guarantee | Tests |
|---|---|
| Light comes out beside where it went into skin or wax, red the farthest, and far from there nothing changes, also with several samples of each pixel | `light_comes_out_beside_where_it_went_in_and_red_the_farthest` |
| It does not pass to what is behind | `light_does_not_pass_to_what_is_behind` |
| The light of the sun and of lamps goes through what is thin and not through what is thick | `light_goes_through_what_is_thin` |
| Shapes and models with a `softness` too small to be seen look as without it, and what is see-through goes over them | `a_material_that_light_hardly_goes_into_looks_like_one_that_it_does_not` |
| A material knows which way the shapes of a face press its surface, without a seam, and where each place is at rest | `a_material_knows_which_way_a_shape_presses_the_surface`, `a_shape_presses_the_surface_along_the_way_that_it_goes`, `what_goes_elsewhere_at_a_seam_is_the_same_at_both_sides` |
