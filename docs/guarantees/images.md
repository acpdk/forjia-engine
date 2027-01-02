# Guarantees: images

| Guarantee | Tests |
|---|---|
| A smooth image shows what is behind it through each pixel as its opacity says, and the colour of its clear pixels is never seen | `a_half_transparent_image_lets_see_half_of_what_is_behind`, `an_edge_goes_little_by_little_without_the_colour_of_clear_pixels` |
| A drawing smaller than its cell shows the average of its pixels | `a_small_drawing_shows_the_average_of_its_pixels` |
| Opaque images side by side, and the tiles of a map, show no line between them | `copies_side_by_side_leave_no_line` |
| A drawing with thickness looks from the front as a flat one, and from its side shows the colours of its edge, also when it is flipped, in pixels and `smooth` | `a_thick_drawing_is_the_same_from_the_front_and_has_a_side` |
| It stops the sun as something solid | `a_thick_drawing_seen_from_above_leaves_a_shadow` |
| A layer goes over all the lower ones whatever the distance, and in each one what is nearer goes over the rest, whatever its place in the scene | `a_layer_goes_before_the_distance`, `what_is_farther_goes_first_whatever_the_order_they_come_in`, `the_highest_layer_is_on_top_of_what_is_nearer` |
| Each `blend` gives the same light in sheets of pixels and in smooth ones | `each_blend_mixes_its_way` |
| An image casts a shadow only when it hides at least half of the light | `what_hides_most_of_the_light_has_a_shadow` |
