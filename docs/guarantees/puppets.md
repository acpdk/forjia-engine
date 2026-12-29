# Guarantees: puppets

| Guarantee | Tests |
|---|---|
| A puppet of one part is drawn as a sprite is, in pixels and smooth | `a_puppet_of_one_part_is_the_same_as_a_sprite` |
| A part bends at its joints without holes and as wide as it was | `a_part_bends_at_its_joints_without_holes`, `a_part_bends_at_the_joint_without_folding_or_getting_thinner` |
| The parts keep their order at any distance | `the_last_part_is_in_front_near_and_far` |
| The rules read where a bone is as it is drawn, and a saved game goes on with it | `a_rule_follows_a_hand_also_after_the_game_is_saved`, `a_puppet_that_looks_to_the_other_side_has_its_bones_there` |
| Each mistake of a puppet is said with its place and its fix | `says_where_each_mistake_of_a_puppet_is` |
