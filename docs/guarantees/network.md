# Guarantees: network

| Guarantee | Tests |
|---|---|
| Everybody plays the same game to the last bit, whatever the network does, and over a good one it is the game of a single computer | `over_a_good_network_the_game_is_the_one_of_a_single_computer`, `over_a_bad_network_everybody_ends_in_the_same_game_and_it_costs_little` |
| A bad connection is only felt by who has it, and they come back after a cut | `one_player_with_a_terrible_connection_does_not_slow_down_the_others`, `a_player_who_goes_silent_leaves_and_comes_back_without_starting_again` |
| What was guessed wrong slides to its place and is not seen as a jump, but what the rules put far away is seen there at once | `over_a_bad_network_everybody_ends_in_the_same_game_and_it_costs_little`, `what_the_rules_put_far_away_is_seen_there_at_once` |
| `network` tells how each player saw the game and what it cost, and refuses players that the game cannot have | `network_tells_how_each_player_saw_the_game` |
| A press that arrives late counts, and once | `a_press_that_arrives_late_counts_once` |
| Nobody changes what they did, plays in the future or does what no player can | `nobody_changes_what_they_did_nor_plays_in_the_future`, `what_no_player_can_do_is_found` |
| No packet, damaged or invented, stops a server or a client | `no_packet_stops_the_server_or_a_client`, `a_damaged_packet_is_refused` |
| Packets go and come whole through a real encrypted connection, and each is from who sent it | `packets_go_and_come_whole_and_from_who_sent_them` |
| Nobody is taken to a server that is not the expected one | `a_door_that_is_not_the_expected_one_is_not_trusted` |
| A full server takes nobody else until somebody leaves, and may put somebody out | `a_full_door_takes_nobody_until_somebody_leaves` |
| Who plays knows at once that the server closed | `who_is_inside_knows_at_once_that_the_door_closed` |
| Who comes late, or was away for long, enters the game as it is, and everybody goes on in the same one to the last bit | `who_comes_late_or_was_away_for_long_enters_the_game_as_it_is`, `who_comes_when_the_game_has_begun_plays_it_as_it_is`, `a_copy_arrives_whole_however_many_parts_are_lost` |
| A game begins when all are in, and everybody knows how it ended, also when packets are lost | `the_game_begins_when_all_are_in_and_everybody_knows_how_it_ended` |
| Who loses the connection gets their place back, and nobody else does | `who_loses_the_connection_gets_the_same_place_back_and_nobody_else_does` |
| Who cannot play is told why: another engine, another game, no place or too late | `who_cannot_play_is_told_why`, `who_says_nothing_or_nonsense_is_not_let_in` |
| `serve` and `join` play one game in several programs, and all end with the same | `a_game_is_served_and_everybody_who_joins_plays_the_same`, `who_has_another_scene_is_told_so_and_who_finds_no_server_too` |
| A person in a window plays with others, and what they press is seen as soon as in a game of one | `a_person_in_a_window_plays_with_somebody_far_away` |
| After a cut, the clock of a player does not run because of what the cut held back | `it_hurries_for_a_slow_connection_and_not_for_one_that_was_broken` |
| A client whose game is not the one of the server says so within a second | `a_client_with_another_game_finds_it_out` |
| In a game for hundreds, each player has what is near as it is, and nothing of what is far | `each_player_has_what_is_near_as_it_is_and_nothing_of_what_is_far`, `players_come_and_go_while_the_game_goes_on`, `what_a_player_cannot_say_is_refused`, `players_far_apart_play_in_one_server_and_come_when_they_want` |
| Who comes to a full game gets the place of who has been away for long, and of nobody else | `who_has_been_away_for_long_leaves_their_place_to_who_comes` |
| A world shared by several servers is one for who plays: nothing is lost, doubled or jumps when it goes from one to another | `a_world_of_several_servers_is_one_for_who_plays`, `a_bad_line_between_servers_loses_nothing`, `a_place_belongs_to_the_nearest_site_and_is_never_nearer_to_a_zone_than_it_is_told` |
| In such a world players come through any server, die, appear in another zone and leave, and each is in one place | `players_come_die_and_go_wherever_they_are` |
| When many are in the zone of one server, the others take a part of it until all have about as many, and nobody notices | `a_crowd_in_one_zone_is_shared_out_and_nobody_notices`, `a_crowd_in_one_corner_is_shared_out_and_the_zones_come_back_when_it_goes` |
| When a server stops, the others go on with all that was in its zone, and its players with them (exception: E289). If it was only busy, it comes back and nothing is twice | `when_a_server_stops_the_others_go_on_with_all_that_it_had`, `a_server_that_was_taken_for_gone_comes_back_and_nothing_is_twice`, `players_go_on_in_the_other_servers_when_one_stops` |
| Servers that share a world find each other, play at the same pace whatever their clocks say, and let in only each other | `servers_find_each_other_and_let_players_go_from_one_to_another`, `who_does_not_know_the_secret_is_no_server`, `an_identity_that_was_written_is_the_same_one`, `several_servers_share_a_world_and_players_come_through_any` |
| In such a world, who loses every line gets their place back through any server | `who_loses_every_line_comes_back_to_the_same_place_through_any_server` |
