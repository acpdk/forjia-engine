# Guarantees: looks

| Guarantee | Tests |
|---|---|
| A game does not wait for effects that its scene does not name, and those it names do not stop the picture later | `effects_are_prepared_when_a_scene_asks_for_them_or_says_that_it_will`, `says_which_effects_the_rules_turned_on_without_the_scene_saying_so` |
| Models prepare nothing for the light that bounces in a level that never turns it on | `a_model_stops_the_light_as_its_shape_does_and_gives_its_own` |
| Work shared between the cores of the processor gives the same, in the same order | `work_in_parallel_keeps_its_order` |
