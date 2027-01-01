# Playing over a network

`forja-net` plays one game from several places. The rules know nothing of it: they read what each player does
with `Input::player`, and a game for several is written, run and verified as one for one player.

## What the rules say

- `Game::PLAYERS` is how many can play, and `Input::player` what each does.
- `Game::seen_by` gives each player their camera, their look and their texts. The world is the same for all, so nothing
  that only one may know is safe in it. `capture --player N` shows what a player sees.

## How it works

Every computer plays the same rules, which give the same bits everywhere, so only what the players do is
sent.

| Who | What it does |
|---|---|
| Server | Plays each tick when it is due, with what has arrived. What is missing is guessed: that player goes on as they were. It tells everybody what each one did, and that is what happened |
| Client | Plays a little ahead of the server. What its own player does shows in the next tick, whatever the distance. The others are guessed to go on as they were, and when the server says otherwise the last ticks are played again before the next picture |

The server is a part of the game program. It needs no graphics card and may run in a rented computer or in the one of a
player.

## The usual mistakes, and what is done about them

| Mistake | What is done |
|---|---|
| What I do is seen late | It is seen in the next tick, before the server knows |
| One bad connection makes everybody wait | The server never waits, and what is guessed of who is late is what the others had guessed already |
| A press is lost | Every packet repeats all that the server may not have. A press that arrives after its tick counts in the next one |
| The game stutters when packets come unevenly | Each client measures how early what it sends arrives and moves its clock little by little, by 1% to 5% |
| Two players see different games | What the server says is played by all to the same bits, and a fingerprint is compared every second |
| Somebody goes faster, or changes what they did | The server owns the clock, takes only what a player can do, and only once for each tick |
| A short cut throws a player out | For 30 seconds the server remembers what they missed, and they catch up. After 5 seconds of silence the rules see an empty place |
| Too much is sent | Only what changes since the last tick that the other side has |

## Connections

A game has the commands `serve` and `join` when its `Cargo.toml` asks for them, with
`forja-cli = { …, features = ["online"] }`, as [the example](../examples/together) does:

    cargo run -p together -- serve examples/together/scene.json --players 2
    cargo run -p together -- join 127.0.0.1:4433 examples/together/scene.json --fingerprint HEX \
        --inputs examples/together/inputs.json

A person joins with a window: `play SCENE --bindings FILE --join 127.0.0.1:4433 --fingerprint HEX`. The game goes on while
their window is hidden, and then they do nothing in it.

`serve` writes at once a line with its `address` and its `fingerprint`, begins when the players are in and ends when the
rules say so, after `--ticks`, or when nobody has been in for 30 seconds. `join` ends with the game or with its input
log. A server on the internet needs its UDP port open.

`forja-connect` opens them. `Door` is the one of the server, `Line` the one of each player, and both carry packets
without waiting for one that was lost. They speak WebTransport, so the same door serves computers and
browsers, over one UDP port.

A page joins with the same command line, which `package_web.py` puts in it or its address says:
`?argument=play&argument=scene.json&…`. It needs Chrome, Firefox or Safari 26.4, and to come over HTTPS. The game may
stand still for some tenths of a second while the browser compiles it, and then it catches up.
`scripts/check_web.py` plays such a game.

- Everything is encrypted. Who joins knows that the server is the right one by its fingerprint, 64 digits that go with
  the address, or because the system trusts it, as with a page.
- A door takes as many as it is told, 16 from one address, and drops what somebody sends faster than a game reads.
- A `Host` gives each one who comes a place, and the game begins when all that it waits for are in. Who plays another
  version of the game is told so. Who loses the connection comes back to the same place, which only the secret number
  of their computer opens. When there is no other, who comes gets the one of who has been away for 30 seconds.
- Who comes when the game has begun, or was away for over 30 seconds, gets a copy of it as it is, compressed: 1 KB with
  12 balls and 7 KB with 600. The physics keep things that no copy has, so at that tick everybody saves the game and
  goes on from it, which makes all of them equal again. That tick takes 0.4 ms longer with 12 balls and 6 ms with 600,
  at most once every 5 seconds. A game whose [`World::save`](../crates/forja-core/src/save.rs) fails cannot be entered
  once it has begun.
- In one computer, a packet goes and comes back in about 0.1 ms, so what is felt is the network and not the engine.

## What it does not do well

- A player far away who turns suddenly is seen to go on for as long as the news take, and then to slide to their
  place, with half or less of it left after 0.07 seconds. What the rules put far away is seen there at once. The
  rules help when nothing turns or stops at once.
- Every computer has the whole game, so a cheat can see through walls. It cannot do what the rules do not allow.
- What was guessed wrong is played again, as many ticks as the delay lasts: with 100 ms between both, about 13 ticks at
  120 per second, and all of them have to fit in the time of a picture. On one core of a server that takes 1 ms with
  40 balls that push each other, 4 ms with 150 and 13 ms with 600. A game with heavy physics needs fewer ticks per
  second or fewer things that move.
- For the same reason it is meant for tens of players. For hundreds there is [another way](#hundreds-of-players).

## Hundreds of players

A game with a `Game::SIGHT` is played in another way: each player only has the things nearer than those metres. The
commands are the same, and [crowd](../examples/crowd) is such a game. Players come and go at any time.

| | Everybody has the whole game | With a `SIGHT` |
|---|---|---|
| For | Some tens of players | Hundreds in one server |
| What is sent | What the players do | How near things are, and what the players near do |
| The same in every computer | To the last bit | About 2 cm beside the player, and 2 cm more for every 10 m |
| A cheat sees | Everything | What is near |

- The rules are the same ones. The client runs them for what it has, so what its player does still shows in the next
  tick, and the server only tells what the client would guess wrong.
- `Game::place_of` says where each player is. The rules must accept that a thing is missing, because in a client most
  are.
- What the rules create is named after who creates it, such as `shot_7_2`, and not after a count of the whole game: a
  client that does not know of a far shot would count another number.
- The game's own state goes to everybody whenever it changes, so it is for a few things. What belongs to somebody goes
  in the `values` of their entity.
- `join` tells how many `things` the player had at the end, and no `hash`, because nobody has the whole game.
- What is fixed in the scene and nobody changed is never sent.

Measured with `cargo test --release -p forja-net --lib how_much -- --ignored --nocapture` in a cloud machine with 4
cores, at 30 ticks per second, which leaves 33 ms for each. There are two boxes for each player, 40 m of sight, 40 to
60 ms of delay and 2% of packets lost:

| Players | Side of the field | The tick | Its packets | To each player | Others are seen wrong by |
|---|---|---|---|---|---|
| 200 | 280 m | 1.2 ms | 2.1 ms | 11 KB/s | 0.1 m at `p95` |
| 1,000 | 632 m | 8 ms | 11 ms | 12 KB/s | 0.1 m at `p95` |
| 1,000 | 316 m | 11 ms | 29 ms | 43 KB/s | 0.3 m at `p95` |

The last one is more than that machine can do.

### One world in several servers

Each server has a site, and each place of the world begins belonging to the nearest one. `world` writes the file that all
of them need, with the address and the site of each, and every server starts with it, in its own computer or in the same one:

    cargo run -p crowd -- world --server 203.0.113.7:4433=-75,0,0 --server 203.0.113.8:4433=75,0,0 --out world.json
    cargo run -p crowd -- serve examples/crowd/scene.json --world world.json --server 0
    cargo run -p crowd -- serve examples/crowd/scene.json --world world.json --server 1

The game begins when all of them are there, and goes on until they are stopped or for `--ticks`. Players join as always,
with the address and the fingerprint of any of them. The file has the keys of the servers, so it must not leave them,
and it is good for 14 days.

- What a thing is counts in one server only. The others have what is within sight of their zone, told by its server
  after each tick with the same packets that a client gets, straight from one to another.
- All of them play the same rules at the same time, so a push or a shot across a border is worked out on both sides, and
  each server keeps the result for what is its own.
- What goes more than 1 m out of a zone is given to the other server, which goes on from there. Until the other one has
  all of it, the first still decides.
- A server with more players than the others gives them some of its zone, and takes it back when they go. Each one moves
  only its own borders, at most 4 m each second, and says where they are after each tick, so nothing has to be agreed
  between all of them. A zone may end far from its site. What counts is the number of players, as if all the computers
  were equal, and with fewer than 8 players for each server the zones are as in the file.
- Each thing is also told to the server that would have it if its own stopped, wherever it is in the zone. When nobody
  has heard a server for 1 s, each of the others goes on with its part, as it was last told. Its players stand still or
  go on as they were for about 2 s, while their clients find the next server.
- If that server was only busy, or the network was cut in two, both sides go on. When they hear each other again, only
  one keeps what both have: the one with the lower number.
- A client has a line to each server whose zone is in sight, and says to all of them what its player does. Crossing a
  border opens no connection, and nothing goes through another server.
- Nobody has to know where a player is to let them in: any server tells them which one to go to. Each server gives an
  equal part of the places, and all of them know whose each place is.
- The servers play each tick at the same moment. The first one in the file has the clock.
- Each server opens a line to each of the others, which proves who it is by its fingerprint, and who opens it by a
  secret of the file.
- The game's own state is of each server, and a client takes that of its zone. What must be one for the whole world goes
  in the `values` of an entity.

Measured as above with `how_much_several`, 4 servers, and 1 to 2 ms with 0.5% of packets lost between them:

| Players | Side of the field | The tick of each | Packets for clients | Packets for servers | To the other servers |
|---|---|---|---|---|---|
| 1,000 | 632 m | 4.1 ms | 3.4 ms | 1.8 ms | 120 KB/s |
| 1,000 | 316 m | 5.7 ms | 9.5 ms | 2.3 ms | 200 KB/s |

One server alone takes 20 ms and 39 ms in all for the same. Nobody was lost. What two servers made at once at a border, in
the rush of the first second, was in both for 1.1 s at most. What went from one server to another was at most 28 cm
from where it was going, and 99 of every 100 things less than 2 cm.

Before each thing had a copy, with the 1,000 players of the 316 m field all in the zone of one server, each of the four
took 29 ms in all 50 s later, and 24 ms if the zones fit from the beginning. Both had by then more things than the
table, because the shots stay.

## Trying it

`network SCENE --inputs FILE` plays an input log, whose spans say of which `player` they are, with a server and a
computer for each player over an invented network. It gives the same answer every time:

| Field | What it says of each player |
|---|---|
| `error_m`, `own_error_m` | How far things were seen from where they really were at that tick, and the same for the `--entity` of this player. Over 0.3 m at `p95` others are seen where they are not: make them turn and stop less suddenly |
| `jump_m` | How much farther than it really did something seemed to go in one tick, which is what is seen as a jump |
| `ahead_ms` | How far ahead of the last news the game is played. Nobody feels it in what they do |
| `late_ticks` | Ticks that the server had to guess because nothing had arrived. About 1 of every 100 is normal |
| `stopped_ticks` | Ticks in which the game stood still, without news for half a second |
| `most_replayed_at_once`, `tick_must_take_less_than_ms` | The most ticks played between two pictures, and what each may take at most for that to fit |
| `bytes_per_second` | What was sent and received, without the 28 bytes that a network adds to each packet |
