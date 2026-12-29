# Guarantees: materials

| Guarantee | Tests |
|---|---|
| `check` says the line of a mistake in the material of a game, without a graphics card | `says_the_line_of_each_mistake`, `says_which_material_is_wrong_and_in_which_line` |
| A material that changes nothing looks like the plain shape or model | `a_material_that_changes_nothing_looks_like_a_plain_shape`, `a_material_that_changes_nothing_leaves_the_model_as_it_is` |
| A shape whose material is missing is drawn plain, and wrong numbers from the rules are ignored | `a_thing_whose_material_is_not_loaded_is_drawn_plain`, `each_thing_has_its_own_numbers` |
