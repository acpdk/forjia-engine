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
  of their computer opens.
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
- For the same reason it is meant for tens of players and not for hundreds.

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
