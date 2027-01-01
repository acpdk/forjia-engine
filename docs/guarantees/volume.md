# Guarantees: volume from a flat drawing

| Guarantee | Tests |
|---|---|
| A flat drawing swells from its outline to its middle, more or less as `volume` says, at any size; a dark line is a groove, and a tile has no outline at the sides of its cell (exception: E311) | `a_disc_of_one_colour_becomes_a_round_cushion`, `more_volume_is_steeper_and_none_is_flat`, `a_dark_line_is_a_groove_and_a_full_tile_has_no_outline`, `a_large_drawing_swells_as_a_small_one`, `a_drawing_with_nothing_or_of_one_pixel_is_no_problem` |
| Each cell of a sheet has the same relief whatever is in the others, and only those that are shown are worked out | `each_cell_is_worked_out_alone_and_only_those_that_are_shown` |
| With `volume`, what looks to the front is as light as with `lit`, and what turns to a lamp or to the sun is lighter, whatever the z of the lamp, also in a drawing with thickness | `a_drawing_with_volume_is_as_light_as_a_lit_one_and_more_where_it_turns_to_the_light`, `a_drawing_with_thickness_and_volume_keeps_its_relief` |
