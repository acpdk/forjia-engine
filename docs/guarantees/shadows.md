# Guarantees: shadows

| Guarantee | Tests |
|---|---|
| When something stops or goes, only the part of each shadow map around it is drawn again, and the shadows are the same | `what_changes_in_a_map_is_drawn_once_and_only_where_it_is`, `the_shadows_of_what_is_still_are_the_same_as_when_all_are_drawn_again` |
| With many lamps, a picture in which the camera jumps looks at no more of their shadow maps than any other | `a_picture_looks_at_a_few_maps_and_in_the_end_at_all` |
| The sun does not come in where the thin walls of a closed house meet the floor or each other (exception: E290) | `the_sun_does_not_come_in_where_the_thin_walls_of_a_closed_house_meet` |
| What matters, `look.focus`, does not shade itself, however far it is | `what_matters_does_not_shade_itself_however_far_it_is` |
