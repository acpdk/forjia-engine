# Guarantees: looks

| Guarantee | Tests |
|---|---|
| A game does not wait for effects that its scene does not name, and those it names do not stop the picture later | `effects_are_prepared_when_a_scene_asks_for_them_or_says_that_it_will`, `says_which_effects_the_rules_turned_on_without_the_scene_saying_so` |
| An exposure that follows the light is the same with any number of pictures per second, stays between its limits, and one picture alone is already used to its light | `the_exposure_follows_the_time_of_the_game_and_not_the_number_of_pictures`, `dark_and_bright_places_come_near_a_middle_grey_and_no_further_than_asked`, `the_first_picture_of_a_level_or_after_going_back_is_already_used_to_its_light` |
| A small lamp or a small dark corner does not change that exposure | `a_small_lamp_and_a_small_dark_corner_do_not_change_the_exposure` |
| Models prepare nothing for the light that bounces in a level that never turns it on | `a_model_stops_the_light_as_its_shape_does_and_gives_its_own` |
| Work shared between the cores of the processor gives the same, in the same order | `work_in_parallel_keeps_its_order` |
