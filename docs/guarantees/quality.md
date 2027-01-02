# Guarantees: quality

| Guarantee | Tests |
|---|---|
| The engine decides whether pictures are joined and lamps are chosen by chance, and no scene can: `look` has no field for it | `a_scene_with_depth_is_steady_and_drawings_are_not`, `many_lamps_are_chosen_when_there_are_too_many_for_the_other_way` |
| What costs the same with fewer pixels is shared out between pictures: it is hard to see, what is seen for the first time does not wait, and what stops ends the same, pixel by pixel | `work_shared_out_between_pictures_is_hard_to_see_and_ends_the_same`, `rooms_take_turns_and_one_seen_for_the_first_time_does_not_wait`, `a_room_ends_with_all_its_sides_of_the_last_moment`, `a_room_has_each_side_and_each_bounce_once_and_in_order`, `the_far_maps_of_the_sun_take_turns` |
| Work is shared out before pixels are given up, and `quality` does neither until 30 pictures per second need it | `work_is_shared_out_before_pixels_are_given_up`, `pixel_art_shares_its_work_out_and_keeps_every_pixel`, `a_picture_without_work_to_share_out_gives_up_pixels_at_once`, `quality_shares_nothing_out_until_30_pictures_need_it` |
| Pixel art is the same, pixel by pixel, whatever the engine decides | `pixel_art_is_the_same_whatever_the_engine_decides` |
| A scene of format 1 that still has one of those fields is told to delete it | `a_scene_of_the_first_format_with_a_field_that_went_away_says_what_to_do` |
