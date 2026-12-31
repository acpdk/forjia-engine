# Guarantees: light prepared before the game

| Guarantee | Tests |
|---|---|
| A file that is damaged, cut or of another version is refused, and never makes the engine read outside it | `a_file_of_light_comes_back_the_same_and_one_that_is_damaged_is_refused` |
| The light of a place, in 16 bytes, is right to one part in a hundred of its colour | `packed_light_is_right_to_one_part_in_a_hundred_of_its_colour` |
| The light that was prepared is less than 8 percent away from the right one, also when the sun, the sky and the lamps change their colour | `the_light_of_a_room_is_right_also_when_its_sources_change` |
