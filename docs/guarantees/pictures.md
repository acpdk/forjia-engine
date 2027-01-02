# Guarantees: the same picture on every system

| Guarantee | Tests |
|---|---|
| With one shape in `screen`, every screen shows the same part of the level with the same texts, and black around | `every_screen_shows_the_same_picture_with_black_around`, `with_one_shape_every_picture_has_it_and_touches_two_sides_of_the_screen` |
| A sprite that is not drawn at its size shows the same pixels on every graphics card | `a_place_between_two_pixels_of_a_sheet_is_always_of_the_one_after_it`, and the scenes that `ci-platforms` compares |
| Up to 100 km from the origin of the level a picture is as sharp as at it (exceptions: E600), and up to 8 km nothing changes | `a_picture_is_the_same_however_far_from_the_origin`, `a_picture_is_measured_from_the_origin_while_it_may`, `the_answer_says_where_things_are_in_the_level_however_far`, `prepare_light_leaves_out_what_moves_and_check_says_when_it_is_old` |
