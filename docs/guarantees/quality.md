# Guarantees: quality

| Guarantee | Tests |
|---|---|
| The engine decides whether pictures are joined and lamps are chosen by chance, and no scene can: `look` has no field for it | `a_scene_with_depth_is_steady_and_drawings_are_not`, `many_lamps_are_chosen_when_there_are_too_many_for_the_other_way` |
| Pixel art is the same, pixel by pixel, whatever the engine decides | `pixel_art_is_the_same_whatever_the_engine_decides` |
| A scene of format 1 that still has one of those fields is told to delete it | `a_scene_of_the_first_format_with_a_field_that_went_away_says_what_to_do` |
