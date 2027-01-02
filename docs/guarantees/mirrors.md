# Guarantees: reflections of the whole scene

| Guarantee | Tests |
|---|---|
| With `look.mirrors`, a mirror also shows the shapes, models, cloth and copies that are behind the camera, with their colour, and follows what changes in them | `a_mirror_shows_what_is_behind_the_camera`, `what_is_see_through_reflects_the_sky_as_without_mirrors`, `what_bends_goes_with_its_bones`, `the_boxes_hold_everything_once` |
| A box that starts to move, or a model whose turn it is to bend, is reflected where it is, and who arrives bends at once | `a_box_that_starts_to_move_is_reflected_where_it_is`, `whoever_is_far_moves_in_turns_and_whoever_arrives_moves_at_once` |
| Drawings that the picture shows are reflected too | `a_sprite_that_the_picture_shows_is_reflected` |
| A mirror is as bright as what it shows, whatever the exposure, with its fog, its clamped textures and its mean glow, and in a mirror seen in a mirror nothing is black | `a_mirror_of_a_bright_scene_is_as_bright_as_it`, `the_fog_of_a_reflection_has_its_colour`, `textures_that_stop_at_their_edge_and_shine_are_reflected_as_they_are`, `a_mirror_seen_in_a_mirror_seen_in_a_mirror_is_not_black` |
| Each side of a thin thing is reflected with its own colour, and metal with two sides does not reflect its own simple copy | `a_mirror_shows_the_side_of_a_thin_thing_that_looks_at_it`, `metal_with_two_sides_reflects_as_metal_with_one` |
| Much hair, much grass, a very small file or a model without size take nothing else out of the reflections | `the_fourth_head_of_hair_is_reflected`, `a_tree_beside_much_grass_is_reflected`, `a_small_file_is_reflected`, `a_model_of_size_0_breaks_no_reflection` |
| What a rough floor reflects, with relief or without it, has little grain while the camera walks and when `play` changes the resolution, and what moves leaves nothing of it there | `what_a_rough_floor_shows_has_no_grain_while_the_camera_walks`, `reflections_get_no_grain_when_the_resolution_changes`, `what_moves_leaves_nothing_of_it_in_a_rough_floor` |
| The shader has room for the deepest boxes that are made | `the_shader_has_room_for_the_deepest_boxes` |
