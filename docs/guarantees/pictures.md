# Guarantees: the same picture on every system

| Guarantee | Tests |
|---|---|
| With one shape in `screen`, every screen shows the same part of the level with the same texts, and black around | `every_screen_shows_the_same_picture_with_black_around`, `with_one_shape_every_picture_has_it_and_touches_two_sides_of_the_screen` |
| A sprite that is not drawn at its size shows the same pixels on every graphics card | `a_place_between_two_pixels_of_a_sheet_is_always_of_the_one_after_it`, and the scenes that `ci-platforms` compares |
