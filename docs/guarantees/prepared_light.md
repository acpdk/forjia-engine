# Guarantees: light prepared before the game

| Guarantee | Tests |
|---|---|
| A file that is damaged, cut or of another version is refused, and never makes the engine read outside it | `a_file_of_light_comes_back_the_same_and_one_that_is_damaged_is_refused` |
| The light of a place, in 16 bytes, is right to one part in a hundred of its colour | `packed_light_is_right_to_one_part_in_a_hundred_of_its_colour` |
| The light that was prepared is less than 8 percent away from the right one, also when the sun, the sky and the lamps change their colour | `the_light_of_a_room_is_right_also_when_its_sources_change` |
| An even light that was prepared looks as one that was not | `an_even_light_that_was_prepared_is_the_even_light` |
| Each side of a thing takes the light of its side, from the finest cube that has it | `each_side_takes_its_own_light_from_the_finest_cube_that_has_it` |
| A colour that changes is seen in the same picture, and leaves nothing behind | `a_colour_that_changes_is_seen_at_once_and_ends_as_in_a_picture_alone` |
| What was not there when the light was computed takes light from what is near it, changes nothing far, and leaves nothing when it goes | `what_arrives_shades_the_light_around_it_and_leaves_nothing_when_it_goes` |
| What arrives sends its colour to what is beside it | `what_arrives_sends_its_colour_to_what_is_beside_it` |
| The light is less than 8 percent away from the right one with a shutter shut and open, when it was computed for both | `what_opens_leaves_the_right_light_shut_open_and_when_it_is_computed_for_both` |
| What opens gives its part of the light as it moves, and none when it is shut again | `what_opens_gives_its_part_of_the_light_as_it_moves` |
| What arrives sends nothing of the sun when it is in the shade, nor to a dark place, which has a wall between | `what_arrives_does_not_light_what_the_sun_or_a_wall_keeps_dark` |
| The sun between two directions of the plays takes a part of the light of each | `the_sun_between_two_known_directions_takes_a_part_of_each` |
| The shaders of a level only know the light that its looks need, so a level without a prepared one draws with the same shaders as before | `shaders_only_know_the_light_that_the_looks_of_a_game_need` |
| `prepare-light` leaves out what moves in the plays unless `--opens` names it, refuses there what never moves, writes a file that the scene takes, and `check` says when it is old | `prepare_light_leaves_out_what_moves_and_check_says_when_it_is_old` |
| Each cube is in one of the two slots where the shaders look, which need no loop to find it | `every_cube_is_in_one_of_its_two_slots` |
