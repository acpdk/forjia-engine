# Guarantees

| Guarantee | Tests |
|---|---|
| The same scene and inputs give the same game, in development and final builds | `the_example_inputs_win_with_the_recorded_result`, `both_plays_are_identical` |
| Development builds give the same game, physics included, on Linux x86-64, Linux ARM64, Windows x86-64 and macOS ARM64 | `the_example_inputs_win_with_the_recorded_result` of each example, run on every system by `ci-fast` and `ci-platforms` |
| The physics give the same bits every time, in development and final builds | `a_pile_falls_the_same_way_every_time`, `the_example_inputs_win_with_the_recorded_result` |
| The same rules play in 2D and in 3D | every test in `crates/forja-core/tests/physics.rs` |
| An entity marked `fast` does not cross a thin fixed wall up to 400 metres per second, nor another thing up to 150 | `a_fast_thing_does_not_cross_a_thin_wall_or_another_thing` |
| Physics given a value that cannot be simulated stop with the name of the entity | `values_that_cannot_be_simulated_say_who_has_them` |
| The largest and heaviest entities do not break the physics, and `check` refuses a scene with too many inside each other | `the_largest_and_heaviest_things_do_not_break_the_physics`, `refuses_too_many_entities_inside_each_other` |
| An entity that rests does not begin to touch again when the rules change it | `changing_a_resting_thing_does_not_make_it_touch_again` |
| State that survives from one play to the next is found, with its tick | `finds_the_tick_where_hidden_state_leaks_in`, `finds_an_ending_that_depends_on_the_play_before` |
| Rules that panic or overflow give an answer, the same in both builds | `rules_that_panic_or_overflow_still_give_an_answer` |
| A mistake in a file never stops the program: it is reported with its place and its fix | `says_where_each_mistake_is`, `rejects_duplicates_unknown_fields_and_trailing_text` |
| A button or trigger pressed and released within a tick counts for one tick | `a_trigger_pulled_and_released_within_a_tick_counts_for_one_tick`, `a_press_shorter_than_a_tick_counts_for_exactly_one_tick` |
| A device that is unplugged leaves nothing held, and one at rest does not hide another | `a_pedal_at_rest_never_hides_another_device`, `virtual_wheels_gamepads_and_joysticks_move_the_game_and_leave_nothing_held` |
| A finger only moves the touch button or stick it landed on, and leaves nothing held | `a_finger_only_works_where_it_landed`, `a_second_finger_neither_moves_a_stick_nor_lets_go_a_button`, `virtual_wheels_gamepads_and_joysticks_move_the_game_and_leave_nothing_held` |
| The rules cannot ask for more force than the player allows | `no_rule_can_ask_for_more_than_the_player_allows` |
| A force of a wheel is only given for half a second at a time (exceptions: E13), and when the game ends | `a_force_is_renewed_before_it_ends_and_stops_once`, `the_gamepad_shakes_near_the_guard_and_stops_when_the_game_ends` |
| Every force reaches a wheel that Linux simulates, with the level and direction of SDL's convention, and is stopped | `a_wheel_is_recognised_steers_and_receives_every_force` |
| A binding to a control that does not exist is reported with its place | `says_which_controls_do_not_exist`, `checks_bindings`, `checks_touch_areas`, `refuses_repeated_names_and_too_many_controls` |
| `play` works in a real window with the keyboard, and answers when Escape or the system ends it | `a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal` |
| A sound is heard as recorded, from the first frame mixed after its event | `a_sound_is_heard_bit_by_bit_from_the_first_frame` |
| The mix never clips, and the sound thread never asks for memory while mixing | `too_many_loud_sounds_neither_clip_nor_ask_for_memory`, `leaves_a_normal_mix_alone_and_never_passes_the_ceiling` |
| Music and loops repeat without a gap | `music_repeats_without_a_gap`, `a_loop_goes_on_without_a_gap_and_as_recorded` |
| A loop follows its value and strength without clicks (exception: E46), and ends when the rules stop giving it or the game ends | `the_value_changes_the_height_of_the_sound`, `changes_starts_and_ends_do_not_click`, `a_loop_is_heard_until_the_game_ends` |
| With too many loops the loudest are heard, one already heard being preferred by 3 dB; if all change at once they may take 0.1 seconds | `above_the_limit_the_loudest_are_heard` |
| The player sets the volume of music and effects | `the_player_sets_the_volume_of_each_group` |
| An audio file that cannot be played is reported with its place | `a_file_that_cannot_be_played_is_reported_with_its_place`, `says_what_is_wrong_with_each_sound` |
| `play` goes on without speakers and says so | `a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal` |
| `listen` saves what the player hears, without speakers | `listen_saves_what_the_player_hears` |
| A game that is minimized or hidden stops, and goes on where it was (exception: E32) | `a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal` |
| A window that loses its place to draw, as in a phone that hides the game, is drawn again (exception: E31) | `drawing_goes_on_after_the_window_is_given_again` |
| A long stop does not make the game run faster afterwards | `a_long_stop_does_not_speed_the_game_up` |
| Above a limit the answer is a clear error | `stops_above_the_entity_limit`, `checks_input_logs`, `limits_how_much_it_reports_and_quotes`, `refuses_a_log_that_would_take_too_long`, `refuses_sizes_outside_the_limit` |
| A damaged or hostile model never stops the program | `random_damage_never_panics`, `a_damaged_rig_never_panics`, `refuses_damaged_or_too_large_rigs`, `absurd_values_never_panic`, `refuses_damaged_data`, `a_wrong_length_in_the_header_is_damage`, `numbers_beyond_their_range_are_limited`, `reads_grey_and_jpeg_textures_and_refuses_the_rest` |
| Above a limit a model, the models of a scene or a picture are refused, before using the memory or the time (exception: E30) | `stops_at_its_limits_before_using_the_memory`, `small_files_that_ask_for_too_much_are_refused_at_once`, `all_the_models_of_a_scene_share_the_limits`, `a_picture_with_too_many_triangles_is_refused`, `a_picture_with_too_many_bones_is_refused` |
| A scene cannot open a model outside its folder, and a model cannot open another file | `only_opens_files_inside_the_folder`, `a_link_does_not_lead_out_of_the_folder`, `refuses_what_it_cannot_show_right` |
| Models are drawn with their colours, textures, relief, light and transparency, turned and at the size of their entity | `a_texture_is_not_turned_and_keeps_its_exact_colours`, `a_model_fits_centred_in_its_box_without_changing_its_proportions`, `relief_is_the_same_as_a_leaning_surface_on_both_sides`, `every_texture_and_number_of_a_material_counts`, `textures_repeat_mirror_or_stop_at_their_edges`, `transparency_is_ignored_cut_or_mixed_as_the_material_says`, `a_far_texture_shows_the_average_of_its_colours`, `hidden_colours_do_not_darken_the_edges` |
| A model moves as its bones and animations say, with its light and shadow | `corners_follow_their_bones_and_not_the_part_of_the_mesh`, `parts_without_bones_move_with_what_they_hang_from`, `values_change_in_steps_straight_or_smoothly`, `a_model_is_drawn_in_the_pose_of_its_animation`, `each_entity_has_its_own_pose_beside_models_without_bones`, `the_light_of_a_model_that_moves_is_the_one_of_a_model_that_does_not`, `the_shadow_has_the_pose_of_the_model` |
| Rules change the animation or its speed without a jump, and a picture shows the one they play | `a_new_animation_replaces_the_one_before_little_by_little`, `the_speed_changes_without_a_jump`, `animations_mix_by_their_weight`, `check_lists_the_animations_and_capture_shows_the_one_the_rules_play` |
| A mistake in a model is reported with its name in the scene, and what the engine leaves out is listed | `check_describes_each_model_and_says_which_file_is_wrong`, `says_what_it_leaves_out` |
| A model never changes how the game plays | `check_describes_each_model_and_says_which_file_is_wrong` |
| Items are drawn turned and with their shape | `turns_items_counter_clockwise`, `balls_and_capsules_are_round`, `light_follows_a_turned_box`, `boxes_and_balls_share_a_picture`, `a_ball_shows_its_front_from_above_and_below`, `turns_around_x_then_y_then_z_of_the_level` |
| A window shows the colours that `capture` saves, whatever its format | `a_window_shows_the_colours_of_the_picture_whatever_its_format`, `a_window_gets_a_format_of_8_bits_or_none` |
| Shadows fall away from the sun, with the shape of the thing, and only when the scene asks for them | `a_shadow_falls_away_from_the_sun_and_only_when_asked`, `a_sprite_casts_the_shadow_of_its_drawing`, `the_sun_has_a_colour_and_the_rest_of_the_light_too` |
| A surface does not shade itself, and shadows do not shake when the camera moves or turns | `a_surface_does_not_shade_itself`, `the_shadows_do_not_shake_when_the_camera_moves_or_turns`, `the_maps_cover_what_is_seen_from_fine_to_coarse` |
| Fog hides boxes, models and sprites by their distance, and is thinner upwards when asked | `fog_hides_what_is_far_and_nothing_without_it`, `fog_with_a_height_is_thinner_upwards`, `fog_covers_models_and_sprites_too`, `capture_shows_what_is_around_the_things_of_the_scene` |
| With a look, light brighter than white keeps its shape and glows evenly; without it, nothing changes | `a_look_keeps_the_shape_of_what_is_brighter_than_white`, `glow_spreads_the_light_evenly_around_bright_things` |
| With a look, edges are smoothed in the place of the real edge, and pixel art keeps its pixels | `a_look_smooths_edges_and_keeps_the_rest`, `a_smooth_edge_covers_as_much_as_the_real_one` |
| Particles are the same in every run, move as their effect says, and hide or add light in the right order | `the_same_tick_shows_the_same_particles_and_each_place_its_own`, `a_particle_moves_grows_and_fades_with_its_age`, `particles_stay_within_their_spread_and_their_box`, `particles_are_born_one_after_another_without_end_or_all_at_once`, `smoke_hides_and_fire_adds_its_light`, `the_nearest_particle_is_on_top_and_solid_things_hide_them`, `an_effect_starts_at_its_tick_and_fog_covers_it` |
| The sky is around the camera, lights each side of a thing and is reflected in metal | `the_sky_goes_from_the_ground_to_the_top_around_the_camera`, `the_sun_is_seen_in_the_sky_but_not_under_the_horizon`, `metal_reflects_the_sky_where_it_looks`, `the_sky_lights_each_side_with_its_colour`, `fog_takes_the_colour_of_the_horizon` |
| Lamps light by distance up to their reach, and add up; the picture does not show how they are shared out | `a_lamp_lights_less_with_distance_and_nothing_beyond_its_reach`, `lamps_add_up_without_showing_the_tiles_of_the_picture`, `a_lamp_behind_a_surface_does_not_light_it`, `each_tile_has_the_lamps_that_reach_it`, `only_the_nearest_lamps_light_when_there_are_too_many` |
| A lamp that asks for it casts shadows to every side; surfaces do not shade themselves, and the sides of its maps are not seen | `a_thing_stops_the_light_of_a_lamp_only_when_asked`, `a_shadow_falls_to_every_side_of_a_lamp`, `a_lamp_does_not_make_a_surface_shade_itself_nor_show_the_sides_of_its_maps` |
| Corners and what is under things are darker, but not what is far behind, what the sun lights or pixel art | `a_corner_is_darker_than_what_is_open`, `what_is_far_behind_is_not_shaded`, `the_sun_and_pixel_art_do_not_have_contact_shade` |
| In pixel art, every pixel becomes a square of whole pixels, with bars around | `each_pixel_grows_to_a_square_with_bars_around`, `a_picture_grows_by_a_whole_number_and_stays_in_the_middle` |
| Sprites keep their exact pixels and do not shake when the camera moves | `a_sprite_shows_its_exact_pixels_and_what_is_behind_its_holes`, `a_sprite_always_takes_whole_pixels_and_does_not_shake_when_the_camera_moves` |
| Animations follow the tick, and maps draw each tile in its place | `an_animation_follows_the_tick`, `a_map_draws_each_tile_in_its_place`, `capture_shows_the_sprites_and_maps_that_the_rules_change` |
| With a palette the picture has no other colour | `a_palette_leaves_its_colours_and_changes_the_rest_to_the_nearest` |
| A mistake in a sprite, a map or their images is reported with its place | `says_where_each_mistake_of_a_sprite_or_a_map_is`, `says_which_image_is_wrong_and_why`, `warns_of_images_whose_pixels_do_not_fit_the_picture` |
| The same frame gives the same picture on the same graphics device | `the_same_frame_gives_the_same_picture` |

Not tested: that sound and forces stop while the game is hidden; a real wheel, gamepad or joystick (E8), so the side a real wheel turns to; real speakers (E16); a sound that starts at the very moment another ends with every voice busy; the close button of the window; a real graphics card and equal pictures on two systems (E2); phones (E31); a window on Windows, macOS and Wayland (E32); final builds outside Linux x86-64 (E35);
a value read from the computer and kept while the program runs (E6).
