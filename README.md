# ForjIA Engine

A game engine written for AI agents, in Rust on [wgpu](https://wgpu.rs). There is no editor: an
agent writes a level as text and rules as code, plays the game without a window and reads the
result as JSON. It is one of the engines of [ForjIA](https://github.com/acpdk/forjia), which uses it for a
new game unless told otherwise.

**State: early.** It draws 3D models with textures and animations, grounds, water, cloth, hair, particles,
smoke, pixel art and drawn characters with bones, with materials that each game writes. It moves things with
physics in 2D or 3D and plays with sound, in a window, in a browser, on a phone or without a screen. Few real
graphics cards and devices have been tried. What comes next is in
[docs/roadmap.md](docs/roadmap.md), and what is not good enough yet in [docs/debt.md](docs/debt.md).

## Try it

You need [rustup](https://rustup.rs), CMake and a C compiler, which build SDL the first time. On
Ubuntu or Debian, `sudo sh scripts/install-linux-packages.sh` installs every package, a software
graphics driver included.

```sh
cargo run -p minimal -- run games/minimal/scenes/arena.json \
    --inputs games/minimal/inputs/win.json --expect won
cargo run -p minimal -- capture games/minimal/scenes/arena.json \
    --inputs games/minimal/inputs/win.json --tick 220 --out arena.png
cargo run --release -p minimal -- play games/minimal/scenes/arena.json \
    --bindings games/minimal/bindings.json --sounds games/minimal/sounds.json
```

| Command | What it answers |
|---|---|
| `schema scene\|region\|input\|bindings\|sounds\|promises` | JSON Schema of the format, the actions and axes of the game, its most players and its ticks per second |
| `check SCENE [--inputs FILE] [--bindings FILE] [--sounds FILE]` | The mistakes of the first file that has any, each with its place and how to fix it; without any, the size, triangles, textures and animations of each model, and a warning for each image whose pixels do not fit |
| `run SCENE --inputs FILE [--expect won\|lost\|playing] [--promises FILE] [--physics] [--entity ID]` | How the game ended, its events and state, whether it [kept its promises](#promises-of-a-game) in every tick and [what is wrong in its physics](#faults-of-the-physics) |
| `verify SCENE --inputs FILE` | Whether two plays are identical, or the first tick that differs |
| `save SCENE --inputs FILE [--tick N] --out FILE.json` | Plays until a tick and saves the whole game |
| `capture SCENE --inputs FILE --tick N --out FILE.png [--bindings FILE] [--player N] [--width W] [--height H]` | What the camera sees at a tick, or what one player of several does, with the [touch controls](#controls) of the bindings if they are given |
| `measure SCENE --inputs FILE [--width W] [--height H]` | How long each picture of the log takes, 60 per second or as many as the game asks for, on this computer, without a window |
| `measure SCENE --inputs FILE --screen HZ [--fps N] [--width W] [--height H]` | [How long a press takes](#how-long-a-press-takes) until it is on a pretended screen that shows HZ pictures in a second |
| `measure SCENE --inputs FILE --tick N [--width W] [--height H] [--pictures N]` | How long the picture of that tick takes when everything moves and when nothing does, how long the graphics card is with [each part](#how-long-each-part-of-a-picture-takes), and the time without its shadows, lamps, models and other parts |
| `judge SCENE --inputs FILE --tick N [--reference FILE.ref] [--out FILE.png] [--width W] [--height H] [--paths N] [--bounces N]` | [Which things have the wrong light](docs/judge.md) in the picture of that tick, how much and because of which light |
| `motion SCENE --inputs FILE --tick N [--pictures N] [--aside M/S] [--ahead M/S] [--turn DEG/S] [--resolution SHARE] [--spread N] [--width W] [--height H] [--out FILE.png]` | [What flickers, jumps or leaves a trail](docs/motion.md) while the camera and the things move, on which entity, where and how much |
| `rehearse SCENE --inputs FILE...` | [Where the shadows of the sun should be fine](#light-and-shadows), from what the camera sees in some plays |
| `network SCENE --inputs FILE [--players N] [--entity ID...] [--delay MS] [--jitter MS] [--loss PERCENT] [--seed N]` | How a game for several players is [seen by each one](docs/network.md) over an invented bad network, and what it costs |
| `serve SCENE [--address IP:PORT] [--players N] [--ticks N] [--world FILE --server N]` | With the feature `online` of `forja-cli`: plays the game that counts for [players on other computers](docs/network.md#connections). A first line says its address and fingerprint, and the last how the game ended. With `--world` it is one of several that share a world |
| `world --server ADDRESS=X,Y,Z … --out FILE` | With the same feature: writes the file for `serve --world`, with where each server is and the place that its zone is around |
| `join ADDRESS SCENE --fingerprint HEX --inputs FILE [--player N]` | With the same feature: plays the log at its real pace as one more player of a game that `serve` serves, and tells how it was |
| `prepare-light SCENE --inputs FILE...` | [The light that bounces](#light-and-shadows), computed before the game from what some plays saw |
| `listen SCENE --inputs FILE --sounds FILE --out FILE.wav [--headphones]` | What the player hears during the whole log, how often each sound played, and the events and loops without one |
| `play SCENE --bindings FILE [--sounds FILE] [--sound-buffer FRAMES] [--music-volume PERCENT] [--effects-volume PERCENT] [--headphones] [--ticks N] [--save-inputs FILE.json] [--orders] [--quality-mode MODE] [--tear] [--fps N] [--width W] [--height H] [--fullscreen] [--force PERCENT] [--reverse-force]` | Opens a window for a person to play; how the game was when it closed. [Another program](#what-a-person-played) can keep what they did and direct the play. Escape closes it unless the bindings use that key. With `online`, `--join ADDRESS --fingerprint HEX` plays in the game of a [server](docs/network.md#connections) |
| `bot SCENE --address 127.0.0.1:PORT:TOKEN [--fps N] [--player ID] [--sounds FILE] [--save-inputs FILE.json] [--width W] [--height H]` | Lets a program play step by step, without a window; [the bot](#the-bot) says how |
| `devices [--watch SECONDS]` | The gamepads, wheels and joysticks connected, the names of their controls, the forces they can do, and which ones move while it watches |

`run`, `verify`, `capture`, `measure`, `judge`, `motion`, `listen`, `save` and `play` go on from a saved game with
`--from FILE.json`. Tick 0 of the inputs is then the next tick of the saved game, while `--tick` still counts
from the start of the game.

Every command prints one JSON object (`ok`, `summary`, `data`, `warnings`, `next`) and exits with
0 (ok), 1 (the check failed), 2 (bad input) or 3 (no graphics driver or no screen).

### How regular a play is

`play` shows 60 pictures in each second, or on a faster screen the whole share of its rate nearest above it:
60 of 120 and 72 of 144. No picture is cut in two, unless `--tear` asks for it to show each one a little sooner.

The player chooses one of three quality modes with `--quality-mode`, and `play` finds the rate and the pixels
for the computer and the screen while the game goes on. No mode turns an effect of the game off:

- `performance`: 60 pictures per second whatever it takes, with fewer pixels if there is no other way. A
  faster screen gets as many as it shows evenly, up to the ticks of the game, if each keeps 0.7 of its width
  and height.
- `balanced`, the one without the option: 60 too, but under 0.7 a few less, such as 40 on a screen of 120 or
  48 on one of 144. A screen of 60 has no even rate between 60 and 30, so there it goes on with fewer pixels.
- `quality`: every pixel. If there is no time for that 60 times per second, it shows 40 or 30, and only then
  fewer pixels.

Before it gives up pixels, `play` shares out between 2 or 4 pictures what costs the same with fewer of them: the
shadows of the sun that are far away, what rooms reflect and the light of `bounced_light`. They then follow what
moves a moment later, which is hard to see, and end the same when it stops. In pixel art only the light that
[bounces in a flat level](#light-that-bounces-in-a-flat-level) is.

A game for competitions can ask for more with `Game::PICTURES_PER_SECOND`, and a player with `--fps N`. A slower
screen shows as many as it can. The rate of pictures never changes the game. It cannot be higher than
`Game::TICKS_PER_SECOND`, 120 unless the game says otherwise, because two pictures of one tick are equal. More
ticks also read the devices more often, but the same inputs then give another play, so the game
chooses them once for everybody. With 720 ticks, pictures move evenly on screens of 60, 120, 144, 240 and 360.

`play` gives these times in milliseconds, each with its `middle` one, `percentile_99`, which 1 of 100 passes,
and the `longest`. A game that feels smooth has them all near the middle one:

- `pictures.between_ms`: from one picture to the next. `per_second` is how many there were.
- `pictures.wanted_per_second`: how many pictures came while each rate was wanted. More than one rate means that
  the quality mode changed it.
- `pictures.change_ms`: how much longer or shorter each picture stayed than the one before it. `uneven` counts
  those of more than 4 ms, or of half a picture on a screen of more than 120. Players feel a game as slow as its
  longest pictures when this is high, though none is late.
- `pictures.late`: stutters, which are pictures that came 1.5 times later than they should after the one
  before: more than 25 ms at 60 per second. `worst` has
  the tick of the longest 5: use `capture` there to see what was in the picture.
- `pictures.ticks_between`: how many pictures were each number of ticks after the one before. With 120
  ticks per second all but a few are 2; other numbers make what moves shake.
- `pictures.resolution`: the share of the width and height that was drawn before enlarging it: the `least`
  of the play, the `last` and how many `changes` there were. `play` lowers it, down to 0.5 at the lowest
  rate of the quality mode, when the last pictures say that the next one will be late, and raises it as soon as a third
  of a second leaves time for more. Null in pixel art and with `smooth_edges` off, which keep their pixels.
- `pictures.draw_ms`: to draw one, until the graphics card ends. A browser does not say it.
- `pictures.input_to_picture_ms`: from reading the devices until their picture is given to the screen.
- `pictures.presses`: [how long a press takes](#how-long-a-press-takes) until it is seen.
- `rules_ms`: the rules and the physics of a tick.

`measure` without `--tick` gives `draw_ms` and `rules_ms` of a play that nobody watches, as fast as the
computer can. There `late` counts the pictures that took longer than there is for each, 1/60 of a second.
What a level prepares while it loads does not count, because a player waits for it before the level begins.

### How long a press takes

`pictures.presses` of `play` has `count`, the keys, buttons and fingers that went down, and the time from
when they did until each moment, one after another. When several go down in one tick, only the first counts:

- `to_read_ms`: the next tick reads the devices.
- `to_drawing_ms`: the first picture with that tick begins.
- `to_picture_ms`: that picture is drawn and given to the screen.
- `to_screen_ms`: the screen could take the next picture, so the player sees this one then at the soonest.

`measure SCENE --inputs FILE --screen 60` gives the same without a window. It plays the log at its real pace,
so a log of 10 seconds takes 10 seconds, on a pretended screen that shows 60 pictures in a second. It pretends
23 presses in each second, which no rule sees. The first 5 seconds of a play take longer, because the engine
is still learning how late a picture can begin: use a log of 20 seconds or more. To compare, change
`--screen` and `--fps`. A game that asks for 120 pictures on a screen of 120 answers sooner than one of 60.

Neither has the time that the device needs to tell the computer, nor the one that the screen needs to light up.

### How long each part of a picture takes

`measure` with `--tick` draws one picture many times and gives the middle times in milliseconds:

- `milliseconds_on_card`: each part by the clock of the graphics card, in the order in which it draws them,
  after `all` of them. `things` are shapes, models, sprites, cloth and hair with their light. Null when the
  card cannot say it ([debt](docs/debt/E171.md)).
- `milliseconds_on_card_nothing_moved`: the same when shadows and reflections are kept from the picture
  before. What a part saves by it is the difference.
- `milliseconds_without`: the whole picture without one thing, by the clock of the computer. It tells what is
  inside of `things`, such as hair, and what an option adds to parts that have another name.

## What a person played

`play SCENE --bindings FILE --save-inputs FILE.json` writes what the person did as an input log when the game
closes, and says it in `data.inputs` and how many ticks it holds in `data.saved_ticks`, also when the game closes
because a level cannot be drawn. Played with `run`, from the same `--from` if there was one, it gives the same
`hash`: a fault that a person found can be repeated, looked at with `capture` and made a test. An input log has
limits, so of a very long play only the first part is saved, with a warning that says how much
([debt](docs/debt.md)).

With `--orders`, the program that started `play` directs it, as an editor does. It writes one JSON object per line
in the standard input, and reads one per line of the standard output:

```text
game     {"tick": 0, "status": "playing", "level": null, "scene": "scenes/arena.json", "paused": false}
program  {"order": "pause"}
game     {"tick": 812, "status": "playing", "level": null, "scene": "scenes/arena.json", "paused": true}
program  {"order": "step", "ticks": 1}
game     {"tick": 813, "status": "playing", "level": null, "scene": "scenes/arena.json", "paused": true}
program  {"order": "resume"}
program  {"order": "close"}
```

- `level` is null in the first scene, and `scene` is the file of the level.
- The first line comes when the game begins. Then there is one after each order, which for `step` is after the
  last of its `ticks`, or `{"error": "..."}` if the order is not understood. The last line is the answer of `play`.
- `step` pauses a game that was not. Its ticks use what the player holds then, and no sound is heard.
- What the player does while it is paused does not count. The game stays in its window.
- A click on the picture of a paused game says what is there, in a line like the others with `pointed`: up to 8
  entities whose box is under the pointer, each with its `tags` and the `place` of its box that was clicked, in
  metres, such as `[{"entity": "coin_1", "tags": ["coin"], "place": [0.1, 0.2, 4]}]`. What is drawn over
  the others goes first, and grounds, maps, water, rooms and what only gives light, particles or smoke go last.
  A game that captures the mouse lets it go meanwhile.
- The end of the standard input closes the game as `close` does, so it never outlives the program that directs it.
- Neither option goes with `--join`, nor is in a game [for players](#what-players-can-see) or in a browser.

## The bot

`bot` lets a program play as a person would: it holds controls, reads what the game says and never
changes anything else. ForjIA's `forjia play run` is that program. It listens on this computer, the
game connects to it, and they write one JSON object per line, in turns:

```text
game  {"hello": "TOKEN", "engine": "forjia", "fps": 60, "actions": ["left", "+x", "-x"], "capture": true}
bot   {"tick": 1, "frames": 6, "hold": {"left": 1, "+x": 0.5}, "capture": "/folder/picture.png"}
game  {"tick": 1, "t": 0.1, "state": {"player.position": [0, 0, 1]}, "targets": {"coin:coin_1": [0, 0, 4]},
       "events": [{"event": "coin_collected", "entity": "coin_2", "at": [1, 0, 0]}],
       "captured": "/folder/picture.png", "audio": {"measured": true, "audible_s": 0.3}}
bot   {"quit": true}
```

- Game time only passes in those steps: `frames` of `--fps`, or `frame_dt` seconds. `+x` and `-x` are the
  two sides of the axis `x`.
- **`state` needs no code.** It has `game.state` (`playing`, `won` or `lost`), `level.complete` (won),
  `level.name` (nothing in the first scene), `player.dead` (lost), the place and the `values` of the entity `player`, and every field of the
  `State` of the rules. A field inside another one goes with a dot, so `ui: Ui { screen }` is
  `ui.screen`. The fields of `State` win over the others: give it a `player: Player { dead }` when a
  player who dies can go on.
- With a menu open, `menu.name`, `menu.entries` and `menu.chosen` say what there is and what would be
  chosen. The bot moves in it with the actions of `Game::MENU_CONTROLS`, and lets go between two presses.
- `targets` are the places to go to: every entity with a tag, as `tag:id`. Give a tag to each
  character, item and exit.
- `audio` measures the mix that `listen` would save.
- `--save-inputs` writes what the bot did as an input log. Played with `run`, it gives the same `hash`, so a
  game that a bot finished once becomes a test.

## A scene

A level is a JSON file. This one is whole, and [the example](games/minimal/scenes/arena.json) has more in it:

```json
{"format": 2, "seed": 7, "background": [0.02, 0.03, 0.06],
 "camera": {"position": [0, 11, 9], "target": [0, 0, 0], "projection": {"kind": "perspective", "fov_degrees": 50}},
 "entities": [
   {"id": "player", "tags": ["alive"], "position": [0, 0.4, 0], "size": [0.8, 0.8, 0.8], "color": [0.1, 0.45, 1]}]}
```

- Places and sizes are in metres, y goes up, turns are in degrees and colours are linear from 0 to 1.
- `fov_degrees` is the angle that the camera sees from top to bottom. For 2D and isometric games, the
  `projection` `{"kind": "orthographic", "height": 10}` shows 10 metres and makes nothing smaller with distance.
- An entity is a box unless something else in it says what it shows, such as a `model`, a `sprite` or a `cloth`.
- `check` finds the mistakes, and `schema scene` explains every field. The sections below say how to use them.

## Rules of a game

The rules are a type with the trait `Game`, and `main` gives it to `forja_cli::run`. Start from
[games/starter](games/starter/src/lib.rs); [games/minimal](games/minimal/src/lib.rs) is a whole small game.

- `State` is what the rules remember between ticks, with `Clone`, `Serialize` and `Deserialize`. Everything that changes goes there or in `World`: what is
  kept elsewhere is neither saved nor repeated, and `verify` finds it.
- `Action` and `Axis` are what a player does, and `ACTIONS` and `AXES` name them for input logs and bindings.
- `check_scene` says what the rules need and the scene lacks, `start` gives the first `State`, and `status`
  whether the game goes on.
- `step` runs in each tick, before the physics. `input.is_held(action)` is true or false, and
  `input.axis(axis)` goes from -1 to 1, from 0 to 1 for a pedal, or in counts for a mouse.
- `PLAYERS` is how many can play at once, 1 unless the game says otherwise and 64 at most.
  `input.player(number)` has what each one does, from 0, and nothing for one who is not in the game. In the input
  log a span has its `player`. `play` gives all the devices to player 0.
  [docs/network.md](docs/network.md) says how one game is played from several places.
- `after_physics` runs when everything has moved, in the same tick: report there what hit something.
- `world.bodies` has the entities by their id, `world.ids_with_tag("coin")` finds some, and `world.camera` is
  the camera. The rules change, add and remove them, and the next picture shows it.
- `world.tick()` is the clock and `world.random_u32()` the only source of chance, which starts at the `seed`
  of the scene. Use no other clock or chance, and nothing whose order changes, such as a `HashMap`: the same
  scene and inputs must give the same game.
- `world.emit("coin_collected", "coin_1")` reports an event, which `run` shows and [a sound](#sound) may
  follow. `world.new_events()` are those of the last tick.
- The other functions of `Game` are in [Levels](#levels), [Menus](#menus), [Sound](#sound) and
  [Force feedback](#force-feedback).

What a player does is an input log. Ticks count from 0, and `to` is the first one without it:

```json
{"format": 1, "ticks": 600, "spans": [
  {"from": 0, "to": 240, "actions": ["right"]},
  {"from": 240, "to": 480, "actions": ["up"], "axes": {"x": 0.5}}]}
```

- Limits: 1,000,000 ticks, fewer with many entities, and 100,000 spans, fewer if many are held at once.
- In a game with several, `players` says how many places are taken, from the first one; without it, all. A log of
  who played alone has 1, so the rules see nobody in the other places.

## Models and textures

A scene names its models and an entity uses one by its name:

```json
"models": {"coin": "models/coin.glb"},
"entities": [
  {"id": "coin_1", "tags": ["coin"], "position": [0, 0, 4], "size": [0.4, 0.4, 0.4],
   "color": [1, 1, 1], "model": "coin"}
]
```

- **The only format is GLB** (binary glTF 2.0), with everything inside: triangles, and textures in PNG
  or JPEG. In Blender: *File > Export > glTF 2.0*, format *glTF Binary*, without compression. The path
  starts at the folder of the scene.
- The model is centred in the box of its entity and as large as fits without changing its proportions.
  `check` shows the `size` of each model, to choose proportions. Y is up, the front looks at +z, and `rotation` turns the model with its box.
- `color` multiplies the colours of the model; `[1, 1, 1]` leaves them as they are.
- Materials: base colour, metal and roughness, normals, occlusion, light of their own, and opaque, cut out
  or see-through surfaces. `check` lists in `ignored` what a model has and the engine does not draw, such
  as lines.
- Limits of one model: a file of 256 MB, 2 million triangles with 2 million corners between
  them, and 256 textures of 8192 pixels a side that
  take 512 MB once decoded. The models of a scene have 1024 materials and 1024 textures at most, and take
  1 GB in the graphics card. One picture shows 50 million triangles at most, counting for
  each entity those that it needs at its distance, so a far tree is a few hundred. When they are more, all
  the models lose a little detail until they fit.
- Export models with all their detail. When a scene is loaded, the engine makes simpler
  versions of each part of a model, and draws the simplest ones that look the same from where they are
  seen. A whole castle may be one model. There is nothing to prepare or adjust, and loading takes about
  3 seconds more for each million triangles on a computer with 4 processors.
- A computer works that out the first time that it loads each model, and reads it from its disk after that, in the
  `forja-engine` folder among the cache files of the user, which takes 1 GB at most and may be deleted at any time.
  It is done again by itself when the model or the engine changes. Nothing of it goes with the game.
- A graphics card of a computer compresses the textures as it loads them, to a quarter of the memory.
  It does so with those of 512 pixels or more a side, if both sides are a multiple of 4. Those that ask
  for square pixels, as pixel art does, keep their exact colours.
- Rules may change `body.model` during the game.

### Animations

A model plays the animations of its file, with bones or by moving whole parts such as a door or a
propeller. `check` lists their names and seconds; a name such as `Armature|Walk` becomes
`armature_walk`.

```json
{"id": "hero", "position": [0, 0.9, 0], "size": [0.6, 1.8, 0.6], "color": [1, 1, 1],
 "model": "hero", "animation": {"name": "idle", "fade": 15}}
```

- `body.animation` holds it in the rules. `animation.play("walk", world.tick())` changes to another one,
  `play_once` stays at its end, such as a fall, and `set_speed` changes how fast it goes without a jump.
  Rules may call them in every tick. To play the same one again, write its `start`.
- The old animation gives way to the new one little by little, in `fade` ticks: 15 unless it says
  otherwise. 0 changes at once.
- A model with bones or animations takes the **height** of the `size` of its entity, whatever its width:
  with its arms held out a person is much wider than the body that collides.
- Without `animation` the model is at rest, usually with its arms held out.
- An animation only changes the picture. The physics do not see it, and one that walks away inside its
  file leaves its entity behind: export it in place and let the rules move the entity.
- Limits: 1024 bones or moving parts in a model, 4 bones for each corner, 4 million values in its
  animations, and a million bones in one picture, counting each entity.

### Expressions

A model may have other shapes, such as a smile or closed eyes: the shape keys of Blender, or the morph
targets of glTF. An entity says how much of each is seen, from 0 to 1, and several are added.

```json
{"id": "hero", "position": [0, 0.9, 0], "size": [0.6, 1.8, 0.6], "color": [1, 1, 1],
 "model": "hero", "expression": {"mouth_smile_l": 0.8, "mouth_smile_r": 0.8, "jaw_open": 0.2}}
```

- `check` lists the shapes of each model; a name such as `jawOpen` becomes `jaw_open`. The same name in
  several parts of a model, such as a head and its eyebrows, moves them all.
- `body.expression` holds it in the rules, which may change it in every tick, for a face that speaks or
  blinks. It changes at once, so go from one number to another little by little.
- The animations of the file change the shapes too. What `expression` names wins over them, and over
  the weights that the file has at rest.
- Without bones or animations of its parts, a model fits in the `size` of its entity as any other, and
  its shapes may leave it.
- Limits: 1024 shapes in a model, counting those of each part, that move 4 million corners together, and
  256 names in an expression.

## Light and shadows

```json
"sun": {"direction": [0.6, 0.7, 0.35], "color": [0.8, 0.75, 0.65], "ambient": [0.14, 0.17, 0.22]}
```

- `direction` points towards the sun. `color` is its light and `ambient` the light that also reaches the
  shadows. Without `sun`, white light comes from above and nothing casts a shadow.
- Everything casts and receives shadows, in 2D too, except see-through surfaces, which cast none, and
  sprites without `relief`, which keep their own colours. `"shadows": false` turns them off.
- There is nothing to adjust: the engine fits the shadows to what the camera sees.
- In a large level seen from near the ground, play it a few times before it is finished, going to different
  places, and give the logs to `rehearse`. It finds how far things are seen and answers with
  `shadow_ends`, to write in `sun`: `"shadow_ends": [3.4, 9.5, 54]`. Shadows are then finer where the
  camera looks, and small leaves get theirs. Where no play went they are at most 4 times coarser than
  without it. Finer shadows have more triangles: measure the game again. Each level has its own.
- Rules may move `world.sun`, for a day that passes.
- Any entity gives light with `lamp`: `"lamp": {"color": [9, 3.6, 1.1], "reach": 14}`. `color` is its
  light one metre away, and at `reach` metres nothing is left. Up to 128 light one picture, the
  nearest to the camera. Rules change `body.lamp`, to make a fire shake. Without `model`, `sprite` or
  `map`, the entity itself is not drawn.
- The box of the entity is the size of its lamp: what shines shows a highlight as wide as it, and no place
  gets more light than there is on the lamp itself. So write the real size: 0.06 for a bulb, that of the sign
  for a sign. One that is almost a point leaves a bright dot on wet or polished things, which comes and goes
  while the camera moves.
- `"shadows": true` in a `lamp` makes things stop its light, except what is inside the box of its
  entity, such as the glass of a lantern. Half of the light behind a see-through surface goes
  through it, so the glass around a lamp shines with its own colour. Each lamp with shadows draws
  the scene around it six times more, so give them to the few that matter: up to 16 in one picture,
  finer when the level has 4 or fewer.

- `"room": true` in an entity makes its box a room: light bounces between the things inside, with
  their colours, and metal and all that shines reflects them. Give one to each room, a box as large
  as it, with the walls and the floor at its sides and nothing in its middle, from where the engine
  looks at it. `sky`, `ambient` and `background` do not light what is inside: of the sky or, without
  one, of the background, only what is seen through a door, a window or an open roof does. Without
  `model`, `sprite` or `map`, the entity itself is not drawn. When something that it sees changes,
  the room is drawn six times more. Up to 8 in one picture, the nearest to the camera.

```json
"sky": {"top": [0.16, 0.36, 0.85], "horizon": [0.62, 0.74, 0.9], "ground": [0.3, 0.27, 0.23]},
"fog": {"visibility": 80, "height": 6, "color": [0.5, 0.6, 0.75]},
"look": {"exposure": 1.1, "glow": 0.05}
```

- `sky` surrounds the level instead of `background`, and takes the place of `ambient`: each side of a
  thing receives the light of what it looks at, and metal reflects it. The sun is seen in it. Give
  `ground` the colour of the floor. Without perspective it is one colour.
- `fog` hides what is far: at `visibility` metres almost nothing is seen. Without `color` it has the
  one of the horizon of the `sky`, or `background`, and far things disappear in it. With `height` it stays near the ground (`y` = 0)
  and gets thinner upwards. It does not cover the sky or the background, which has no distance.
- `fog` with `"lit": true` takes the light that crosses it: it shines around the sun and the lamps,
  shadows make rays in it, and it is dark in the night. Without `color` it is white, and it also covers
  the sky, so in the open it needs a `height`. A `visibility` of 50 to 100 is enough to see the rays.
- `look` treats light as a camera does: `exposure` makes everything brighter or darker, `glow` spreads
  light around bright things, and what is brighter than white keeps its shape, its detail
  and its colour. The sun and
  what gives light may then go above 1. Without `look`, colours are shown exactly as they are written,
  which is what pixel art usually wants.
- `look` gets used to the colour of the light, as an eye does: white paper looks white in the evening sun
  and beside a lamp, and some of the warmth stays. So write lights as they really are. Another style
  is a few numbers away: `"used_to_light": 0` keeps the colour of the light, as a film does;
  `"colors": "vivid"` with a `saturation` of 1.3 is a strong one; and `tint`, `contrast` and
  `saturation` make any other, up to black and white. Pixel art, `vivid` colours and a camera without
  perspective keep the colour of the light unless `used_to_light` says otherwise.
- `look` with `"auto_exposure": {}` follows how bright the picture is, as an eye that enters a cave and
  gets used to the dark. It multiplies `exposure`, from `least` (0.25) to `most` (4): a lower `most`,
  such as 1.5, keeps the night darker. It does nine tenths of the change in `brighten_seconds` (1.5) or
  `darken_seconds` (0.5) of the game, with any number of pictures per second. The first picture of a
  level and `capture` are already used to their light. Bright places still look brighter than dark ones.
- `look` also smooths the steps at the edges of things, except in pixel art. `"smooth_edges": false`
  turns it off, for flat drawings whose pixels should stay sharp.
- `look` darkens corners and what is under things, where less light from all sides arrives, except in
  pixel art. `"contact_shade": false` turns it off.
- `look` with `"bounced_light": true` follows the light around the camera, up to about 100 metres away,
  as things stop it and send it to each other: the ground in the sun lights a wall with its colour, and
  the sky does not enter a house. It works in any level, open or closed, and needs no `room`; where there
  is one, the room counts. Models with bones receive this light but do not change it. It is for
  computers with a capable graphics card, and has not been measured on one yet: `measure` says what
  it takes. When something changes, the light goes to the new one little by little, in about a third of
  a second at any rate of pictures, so that no picture waits for all of it.
- `"prepared_light": "level.light"` beside `bounced_light` computes that light before the game is played,
  for a level that is finished: it is closer to the real one, and each picture takes less. Write it, play
  the level a few times going everywhere that can be reached, and give the logs to `prepare-light`. It
  takes from one to ten minutes and writes that file, of 10 to 50 MB, beside the scene. The sun, the
  sky and the lamps may change their colour in the game, and the sun may move between the directions that
  it had in the plays. What moved in the plays is not in it, but the 128 things nearest to the camera that
  were not there, or are elsewhere now, take away from what is near them the light that they stop, and send
  it their own. They count as a box or, models too, as a ball as long and wide as they are. Cloth, sprites
  and what broke only receive this light. Where something was before it left, its shade stays,
  unless it is named with `--opens`: `prepare-light SCENE --inputs FILE... --opens door gate` also computes
  the light with each of those doors as open as some play had them, up to 8, and the light goes in and out
  with them. Each one takes up to twice as long again, and two doors count as if each opened alone. A lamp that
  moves lights only what it reaches. Run it again when something still changes; `check` says when it is old.
- `look` with `"mirrors": true` makes the shiny surfaces of models, such as a polished floor, a puddle
  or a metal, reflect the whole scene, where it is, also what is hidden or behind the camera. The rougher
  they are, the more it blurs, and a matt one shows nothing. What the picture does not show is a little
  simpler in them, so nothing needs to be prepared and no `room` is needed for it. Sprites, puppets and maps
  are reflected only where the picture shows them, and fire, smoke, particles and water are not. It costs the most when a large part of the picture shines.
- `look` with `"rain": {"wet": 1, "falling": 0.6}` wets every model under the open sky, with nothing to
  prepare: stone, wood and cloth darken, a film of water shines, puddles stay where flat ground is lower, as at the foot
  of a kerb, and the drops leave rings in it. Under a roof it is dry, up to about 50 metres from the camera; a wall gets half. `wet`
  stays when the rain stops: take it down little by little with `world.look`. Use it with `mirrors`, and give
  lamps their real size. It turns on `contact_shade`. The drops in the air are an `emitter` of the
  game, and the sky and the sun are those that the game writes. Plain shapes without a material stay dry.
- `look` with `"focus": {"on": ["hero"]}` says what the player looks at, such as the two that talk. The sun
  and the lamps give it the shadows of real light: fine where two things touch, and softer the further
  they fall, as the real sun and a lamp of its size leave them. It is for talks and close views: what is
  near the camera gets coarser shadows from the sun, and each pixel near what matters takes longer. The
  rules turn it on and off with `world.look`.
- `look` shows the colours of a 3D scene as an eye sees them: the same in the light and in the shadow,
  and white little by little when very bright. Ask for nothing to get it. `"colors": "vivid"` makes them
  stronger, as pixel art has them. For a scene that looks real, leave `tint` and
  `saturation` at 1; a `contrast` of 1.1 to 1.2 is that of a photograph, and changes no colour. Then get
  these right, in linear RGB:
  - The light: `schema` says the colours of the sun, the sky, a fire and a bulb.
  - The surfaces: `check` lists in `colors` the share of red, green and blue that each material of a model
    sends back. Real ones are near these, which were measured: snow 0.85, paper 0.83, marble
    `[0.83, 0.79, 0.75]`, concrete 0.51, sand `[0.44, 0.39, 0.23]`, brick `[0.26, 0.1, 0.06]`, terracotta
    `[0.56, 0.21, 0.11]`, fresh asphalt 0.04, charcoal 0.02, grass `[0.11, 0.13, 0.04]`, leaves `[0.1, 0.15,
    0.06]`, light skin `[0.54, 0.31, 0.22]`, dark skin `[0.17, 0.08, 0.06]`. Nothing is under 0.02 or over 0.9.
  - The strength: `capture` answers with the `light` of the picture. `white` and `black` are the shares of
    pixels that lost their shape: change `exposure` when one is over 0.02. `dark`, `middle` and `bright`
    are the mean colours of the darkest quarter, of the half in the middle and of the brightest quarter.
    Compare them with the surfaces that are there: under a clear sky, shadows are bluer than their
    surface, never yellower.
- `look` gives the picture its colour: `tint` multiplies red, green and blue, as a filter (`[1, 0.85,
  0.7]` is warm), `saturation` goes from 0, black and white, to 2, and `contrast` from 0.5 to 2. With
  1 everywhere, nothing changes.
- A drawing, with light in steps and a dark line around things, is made with materials: copy it from
  [examples/](examples/README.md).
- How sharp and how steady a picture is belongs to the engine, and a scene has nothing to say about it:
  - Pictures of a 3D level with a `look` are joined with the ones before, so that edges and thin things do not
    shake or break up when something moves, and fewer pixels are hard to tell from all of them. Something of
    what moved fast may be seen for a moment behind it. `capture` joins 16 pictures of the same moment, so it
    takes longer, and shows what is seen when nothing moves. With `"smooth_edges": false`, without a `look`
    and in levels of drawings seen without perspective, each picture is alone.
  - With more than 16 lamps with shadows, or more than 64 in all, each pixel of those pictures looks at a few of
    them chosen by chance. Up to 512 light one picture and the 128 nearest to the camera may have shadows,
    less fine the farther they are. A little noise may stay in shadows.
  - `play` lowers the resolution when the computer needs it, as the [quality mode](#how-regular-a-play-is) of the
    player says.
  - None of it touches pixel art, whose pixels are always exact.
- Rules may change `world.sky`, `world.fog` and `world.look` too.
- A level prepares when it starts what its `look` turns on. If the rules may turn on more in the middle
  of it, say so in `"other_looks": [{"mirrors": true}]`, or the picture stops for a moment when it comes,
  with `bounced_light` models send no light back, with `mirrors` they are not reflected, and with `rain`
  nothing gets wet. A game without `rain` in any of them does not wait for its shaders.
  Commands that play warn of what is missing there. `exposure`, `glow` and the colours need nothing.
- The same goes for things. `play` prepares while a level loads everything that its files name and what its
  entities have. What only the rules make appear goes in `"may_show": ["water", "lamps"]`: `water`, `pools`,
  `smoke`, `cloth`, `hair`, `labels`, `rooms`, `lamps`, `lamp_shadows`, `flat_shadows`, `sun_shadows` and
  `fog`. Without it the picture stops for a moment the first time, and commands that play warn of it.
- The game waits for the first picture of each level, so nothing happens in it before it is seen. The more a
  level has or may show, the longer that takes, above all the first time on a computer: drivers keep what they
  prepared for the next one. So say only what may really come.

## Materials of the game

The engine has no lava, marble or rust: the game writes how a surface looks, as a function that the
graphics card runs for each pixel. The engine then lights it as everything else, with its shadows,
reflections, fog and light that bounces.

```json
"materials": {
  "lava": {"file": "materials/lava.wgsl", "numbers": {"heat": 6, "hot": [1, 0.22, 0.03]}}
},
"entities": [
  {"id": "rock", "position": [0, 1, 0], "shape": "ball", "size": [2, 2, 2], "color": [0.1, 0.1, 0.1],
   "material": {"name": "lava", "numbers": {"heat": 3}}}
]
```

```wgsl
fn surface(at: At, plain: Surface) -> Surface {
    let crack = 1 - smoothstep(0, 0.05, abs(smooth_chance(at.own * 3 + at.seconds * 0.1) - 0.5));
    var out = plain;
    out.glow = at.numbers.hot * at.numbers.heat * crack;
    out.roughness = 0.9;
    return out;
}
```

- `plain` is the shape without a material, with the `color` of its entity, or the model as its file says,
  with its images. Return it with what you change:
  `color`, `metallic`, `roughness`, `shine` (what it reflects seen from the front if it is not metal: 0.04 in
  nearly everything, 0 in a drawing), `reflectivity` (the share of what is around that it reflects to the camera
  there, for a file that knows it better, as that of water does: 0 leaves it to `shine` and `roughness`), `normal`,
  `glow` (light of its own, that may be above 1), `open` (the share of the light from all sides that
  arrives), `sheen` (light of short hairs at its edges, as velvet has), `transmission` (the share of the
  light behind it that comes through, as in a curtain or a leaf), `is_unlit` (its colour as it is, without light)
  and `opacity` (where it is less than `cutoff`, 0.5, there is a hole, in its shadow too).
- `at` says where the pixel is: `own`, metres from the middle of the thing, which turns and moves with
  it; `world`, metres in the scene (when the camera is more than 8 km from its origin, from the nearest
  multiple of 16,384 m along each axis); `uv`, from 0 to 1 on each side of a box or around the others;
  `size`, `normal`, `to_eye`, `seconds`, `numbers` and `wind`, that of the scene in metres per second, turned
  as `own`.
- `smooth_chance(place)` is noise from 0 to 1 that is the same on every graphics card: a place 1 away
  has another value. Add it at several sizes for stone, rust, clouds or wood. `chance(vec3i)` is one
  value for each whole place.
- `numbers` are what each entity may have different, one number or lists of 2 to 4. The rules change them
  in every tick: `body.material.as_mut().unwrap().set("heat", 9.0)`.
- `images` are up to 16 PNG or JPEG files of the same size that the function reads by their names, such as
  `"images": {"moss": {"file": "moss.png"}, "bumps": {"file": "bumps.png", "holds": "numbers"}}`.
  `image_at(moss, soft, at.uv * 4)` is a pixel of one, which repeats beyond its edges; `pixelated` in place
  of `soft` keeps the squares of pixel art. `numbers_at` does the same for one that holds numbers.
  `out.normal = relief_at(at, numbers_at(bumps, soft, at.uv))` gives the surface the relief of an image,
  with its green up as in glTF.
- `"corners": {"cells": 64, "reach": 0.3}` makes the same file move the corners of things, as waves, grass
  or a flag, with a second function:

  ```wgsl
  fn corner(at: At) -> vec3f {
      return at.own + vec3f(0, sin(at.own.x * 4 + at.seconds * 2) * 0.3, 0);
  }
  ```

  It says where the corner at `own` goes, at most `reach` metres away. The engine finds where the bent
  surface looks, and its shadow bends too. `cells` are the squares along the longest side of a shape; a
  model keeps its corners. In the other function `own` is the place after it moved, and `uv` that before.
  Where a box has an edge, the same `own` must move the same, or it opens. What it hits does not bend.
  With `"near_camera": true` the corners of a box are closer to each other near the camera, and as many in
  all, for the sea or a large ground. There, leave out what is smaller than `at.apart`, the metres to the
  next corner, or it changes as the camera moves.
- The engine lights a surface as a real one. With a third function in the file it takes the light of the
  sun and of each lamp as the game says: in steps as in a drawing, or soft as skin and wax:

  ```wgsl
  fn light(at: At, facing: f32, clear: f32) -> vec3f {
      return vec3f(smoothstep(0.4, 0.45, facing * clear));
  }
  ```

  It gives the share of that light that arrives, in red, green and blue. `facing` is 1 where the surface
  looks at the light, 0 at its side and -1 where it looks away, and `clear` is what is not in the shadow,
  from 0 to 1. A real surface is `vec3f(max(facing, 0) * clear)`. `light_from(at, direction)`, also in
  `surface`, is the light that comes from all sides on what looks there, for a bright edge in `glow`.
- `"sees_behind": true` is for glass, water, hot air or a shield: what is behind is already in the
  picture, and the file reads it. This is a glass that bends it and takes some of its colour:

  ```wgsl
  fn surface(at: At, plain: Surface) -> Surface {
      let bent = refract(-at.to_eye, at.normal, 1 / 1.5);
      let behind = behind_at(picture_at(at.world + bent * 0.1));
      var out = plain;
      out.color = vec3f(0);
      out.roughness = 0.05;
      out.glow = behind.color * vec3f(0.8, 0.95, 0.85);
      return out;
  }
  ```

  `picture_at(place)` is where a place of the scene is in the picture. `behind_at` gives the `color` that is
  there, its `place` and whether it `is_sky`, so `distance(behind.place, at.world)` is how much water there
  is. The surface also reflects the picture. Those that are nearer see the others. Only a `shape` can have
  it, it leaves no shadow, and what is hidden or out of the picture is not there to be found.
- `"look": {"films": [{"name": "ink", "numbers": {"dark": 0.8}}]}` lays such materials over the whole picture,
  up to 8, one after another. There `plain.color` is the picture, `at.uv` the place in it, and the `color`
  that the function returns takes its place: lines around things, hot air, or the view under water.
  Texts, labels, particles and the smoke of rooms go over them, and then the colours of `look`.
  `away_at(uv)` is how many metres in front of the camera the picture is there, and `pixel_size()` the size of
  a pixel in `uv`. [examples/](examples/README.md) has a drawing made so.
- `"reads_grid": true` is for what has other numbers in each place and changes with the game, such as
  smoke, ripples or what is burnt. The rules make a grid of up to 65536 cells of 4 numbers over the box of
  the thing, and fill it as they want:

  ```rust
  body.grid = Grid::new([64, 1, 64]);
  body.grid.as_mut().unwrap().set([10, 0, 32], [0.2, 0.0, 0.0, 0.0]);
  ```

  `grid_at(at.own / at.size + 0.5)` reads it in both functions, little by little from one cell to the next,
  `cell_at(vec3i(10, 0, 32))` reads one, or the nearest beyond its ends, and `grid_size()` says how many
  there are. Without a grid all is 0. Grids are saved with the game. Only a `shape` can have it.
- `"fills": true` is for what fills a box, such as smoke, a cloud, dust or a flame. Its file has `inside`
  in place of `surface`, which says what there is at each place, and the engine adds what each pixel
  crosses, with the light of the sun, the sky and the lamps that gets there and their shadows:

  ```wgsl
  fn inside(at: At, plain: Inside) -> Inside {
      var out = plain;
      out.thick = 3 * smoothstep(1.0, 0.0, length(at.own / at.size) * 2);
      return out;
  }
  ```

  `Inside` has `thick`, how much it hides in a metre (0 is nothing, and 3 nearly all), `color`, which begins as
  that of the entity, `open`, the share of the light that gets to it, and `glow`, light of its own. With
  `for_light()` only `thick` is wanted, to know how much light gets through, so leave out the small details
  there, but say a little where they may still put something: around the places where it gives 0, nothing is
  drawn. It is asked there in the cells of the grid, or in 24 along the longest side, so something thinner than a
  cell may get lost. `inside` is called many times for each pixel: read images with `image_at_level` and `numbers_at_level`,
  and return early where there is nothing. Only a box can have it, and it leaves no shadow on the rest.
- The file is WGSL with functions, constants and structures, without anything that starts with `@`.
  `check` finds its mistakes without drawing and says their line. It refuses what some graphics card
  does not have. Call `image_at`, `numbers_at`, `relief_at`, `dpdx`, `dpdy` and `fwidth` outside any `if`
  or loop, or Chrome refuses them. Inside, `image_at_level(moss, soft, at.uv, 0)` and `numbers_at_level`
  read an image.
- A `shape` that does not `break` or a `model` can have a material. On a model it covers all its parts,
  and only the parts that its file makes see-through show what is behind when `opacity` is less than 1.
  `own` does not follow the bones: on a model that moves them, place marks with `uv`.

## Text

Points and warnings are `texts` over the picture, with the fonts of `fonts`:

```json
"fonts": {"title": "fonts/title.ttf"},
"texts": {
  "points": {"text": "Points: 0", "font": "title", "place": "top_left", "offset": [0.04, 0.04],
             "size": 0.06, "color": [1, 1, 1], "outline": [0, 0, 0]}
}
```

- `size` is the height of a line, and `offset` goes from `place` towards the middle. Both are shares
  of the shorter side of the picture, so the text fits a phone and a computer. `\n` starts a line.
- Letters are sharp at any size. In pixel art they take whole pixels of the small picture.
- `check` says which letter a font does not have. The engine brings no font: use one whose licence
  lets you give it with the game.
- Rules change what it says, add texts and remove them in `world.texts`.
- Icons are letters too: with a font of icons, `"text": "\ue5cd"` shows the one with that code, in
  any colour and size.

Signs, screens and names are the `label` of an entity, with the same fonts:

```json
{"id": "sign", "position": [0, 2, 0], "size": [1.5, 0.5, 0.05], "color": [0.3, 0.2, 0.1],
 "label": {"text": "Exit", "font": "title", "size": 0.3, "color": [1, 0.8, 0.3]}}
```

- `size` is in metres. The letters are painted in the middle of the side that looks at +z before the
  entity turns: they turn with it, take the light and are seen in reflections.
- `"place": "above"` puts them over the entity, always towards the camera and without light, as the
  name of a character. An `outline` makes them easy to read over anything. Walls hide them.
- Rules change them in `body.label`.

## Particles

The engine has no effects of its own: it has what they are made of, and each game describes its own in
`effects`. This is a whole campfire, with flames, smoke and embers:

```json
"effects": {
  "fire": {"count": 7, "life": 1.4, "size": [0.7, 1], "stretch": 1.25, "within": 0.4, "spread": 8,
           "made_of": "flames", "color": [[6, 3.8, 0.7], [0.95, 0.25, 0.008]],
           "opacity": [0.9, 0.9], "ragged": 1, "wind": 0.5, "grows": true, "begun": true,
           "with": ["fire_smoke", "embers"]},
  "fire_smoke": {"count": 44, "life": 3.2, "size": [0.35, 1.9], "above": 1, "within": 0.5,
                 "speed": [0.8, 1.4], "spread": 12, "gravity": [0, 0.6, 0], "drag": 0.6, "swirl": 0.5,
                 "color": [[0.12, 0.12, 0.12], [0.3, 0.3, 0.3]], "opacity": [0.2, 0],
                 "ragged": 1, "lit": true, "wind": 1, "grows": true, "begun": true},
  "embers": {"count": 26, "life": 1.7, "size": [0.013, 0.005], "above": 0.2, "within": 0.6,
             "speed": [1, 2.8], "spread": 25, "gravity": [0, 1, 0], "drag": 0.9, "swirl": 0.6,
             "color": [[14, 7, 2], [6, 1.2, 0.1]], "opacity": [1, 0.4], "adds_light": true,
             "stretch": 2.5, "wind": 1, "grows": true, "begun": true}
},
"entities": [{"id": "campfire", "position": [0, 0.1, 0], "size": [0.8, 0.1, 0.8], "color": [1, 1, 1],
              "emitter": {"effect": "fire"}, "lamp": {"color": [5, 2.6, 1], "reach": 8}}]
```

`scripts/pictures/flames.json` of the engine has it with an explosion beside it.

- `with` shows other effects with one, in the same box. `above`, `within` and `wait` say how many metres
  over the box, in what share of it and how many seconds later each one starts.
- With `"grows": true` the numbers are those of a box a metre wide, and the box says how large the effect
  is: with 0.1 the fire is that of a torch and with 4 that of a house, which also moves slower.
- With `"begun": true` it was already there when the game starts. Without it, the first picture has nothing.
- To check an effect without looking at the picture, `capture` answers with `effects`: for each entity,
  its `particles` alive at that tick and about what share of the picture it `covers`, from 0 to 1. What
  is seen through counts less, and walls do not count. It warns when the rules start an effect that the
  scene does not have.
- The pairs are the start and the end of each particle, except `speed`: the slowest and the fastest.
  They are born in the box of the entity, whose shape is not drawn; its model, sprite or map is.
- `"made_of": "flames"` makes each particle a whole flame that stands where it is born, twice as high as
  its `size`. A few are enough. `color` is where it is hottest and where it is coldest: make the cold one
  dark, near 1, because light that is red and bright ends pink. Other colours give blue or green fire.
  `ragged` gives it small tongues and veins, as real fire has; without it, it is smooth, as in a drawing.
- `"made_of": "blast"` makes puffs that burn first and end as smoke. `color` is their fire and their smoke.
- `wind`, from 0 to 1, is how much the `wind` of the scene moves them. They need `drag` to follow it.
- With `ragged` a moving noise eats their edges: flames get tongues that are redder at the end, and
  smoke gets curls. `stretch` makes them longer along the way they go, for flames, rain and sparks.
- With `"lit": true` the sun, the sky and the lamps give their light to smoke, dust or steam, and
  each puff gives shade to those behind it.
- `image` puts a picture on each one: `{"sheet": "fire", "animation": "burn"}`, from the `sheets` of
  the scene. The animation lasts as long as the particle and each cell melts into the next.
- `"spin": [90, 180]` turns them, in degrees per second, for leaves or debris.
- `drag` is the air that slows them, and `swirl` how many metres its turns take them away from their
  way. With `drag`, `gravity` is also the wind: they end at `gravity` divided by `drag`.
- They end softly where they meet a solid thing, without a line.
- `"once": true` makes all of them come out together and end, as in an explosion. Rules start it with
  `body.emitter = Some(Emitter { effect, start: world.tick() })`.
- With `"adds_light": true` a particle adds its light to what is behind, which suits sparks and magic.
  Where many meet they turn white, so flames keep their orange better without it.
- They light nothing: a fire needs a `lamp` too. What shines in a `room` reflects them, except the
  nearest to its middle.
- Particles never change the game, and the same tick always shows the same ones. When the entity moves
  they move with it, or stay behind with `"trail": true`, as the smoke of a train.
- One picture shows 200,000 particles at most. What costs is the part of the picture that they cover, one over
  another: a few large ones look better than many small ones. When the large ones cover it more than 6 times,
  they are drawn with a quarter of the pixels, on every device alike.

## Smoke that fills rooms

The smoke of a grenade or a fire is not an effect but part of the game: it fills the rooms, leaves
them through their doors, hides players and lets a shot through. An entity gives it with `smoke`:

```json
{"id": "grenade", "position": [0, 0.1, 0], "size": [0.1, 0.1, 0.1], "color": [1, 1, 1],
 "physics": {"motion": "dynamic"},
 "smoke": {"volume": 200, "life": 18, "color": [0.6, 0.6, 0.6]}}
```

- `volume` is the space that it fills, in cubic metres, and `life` the seconds until nothing is left.
  It comes out in `fill` seconds, 1 unless it says otherwise, and hides almost everything behind
  `visibility` metres of it, also 1.
- The scene needs [physics](#physics) in 3D. What is `fixed` stops the smoke, and so do `kinematic`
  boxes, such as a door; when it opens, the smoke goes on. People and `dynamic` things do not.
- Rules start it with `body.smoke = Some(Smoke { start: world.tick(), .. })`. It ends when its entity
  is removed.
- `world.pierce_smoke(SmokeHole { from, to, radius, seconds })` opens a hole that closes little by
  little: from the gun to where `World::cast_ray` says that the shot ends, or with `from` and `to` in
  the same place for an explosion.
- `world.seen_through_smoke(from, to)` says how much is seen from one place to another, from 0 to 1,
  so that a guard does not see through it. `world.smoke_at(point)` says how thick it is there.
- The sun, the sky and the lamps light it. It casts no shadow on other things.
- All the smoke of a scene fills 4,000 cubic metres at most.
- How long it takes on a graphics card has not been measured yet; `measure` tells the time without it.

## Ground

`land` shows ground made of heights, such as a valley or a mountain, in the box of an entity:

```json
"lands": {"valley": {"heights": "valley.png", "colors": "valley-colors.png"}},
"entities": [{"id": "ground", "position": [0, 0, 0], "size": [1000, 130, 1000], "color": [1, 1, 1],
  "land": "valley", "material": {"name": "grass"}}]
```

`heights` is a grey PNG of 2 to 4,097 pixels a side, best of 16 bits: black is the bottom of the box and
white its top, the first row is at -z and the first column at -x. `colors` is stretched over all of it.
Its squares are small near the camera and large far away, so its size costs nearly nothing. A `material`
of the game starts from those colours, and `at.normal.y` says how flat the ground is there. The ground
cannot be turned. With `"physics": {"motion": "fixed"}` people walk on it and things rest on it, in 3D only.

## Models in many places

`copies` draws one model in thousands of places, such as the trees of a forest, and counts as one entity:

```json
"copies": {"forest": {"file": "forest.json"}},
"entities": [{"id": "trees", "position": [0, 0, 0], "size": [6, 9, 6], "color": [1, 1, 1],
  "model": "pine", "copies": "forest"}]
```

The file is a JSON list with `[x, y, z, turn, size]` for each copy: the middle of its bottom, in metres
from the entity, the degrees that it is turned around y, and its size, where 1 is that of the entity.
A scene shows 200,000 copies at most. They are only drawn: what a player touches needs its own entity.
To move them with the wind, give the entity a `material` whose `corner` reads `at.wind`, with a `reach` as
short as it can be: the longer it is, the more it costs. Their shadows go with them.

## Water

`water` fills the box of an entity up to its top: a puddle, a river, a lake or the sea. Its `color` is
the one it has where it is deep.

```json
{"id": "lake", "position": [0, -2, 0], "size": [80, 4, 80], "color": [0.03, 0.12, 0.12],
 "water": {"waves": 0.05, "direction": [1, 0.4], "clarity": 4, "foam": 0.5}}
```

- Whatever moves in the water leaves rings and a wake by itself, higher the faster it goes, and a stone
  in a river does too. `World::stir_water(place, radius, height)` does it for what is not an entity, such
  as rain or a shot, and `World::ripples` lists them, so that a test can check them without a picture.
- There is no kind of water in the engine: these numbers make each one. A puddle: `waves` 0.001,
  `clarity` 3, `foam` 0. A river: 0.05, 2 and 0.6, with a `flow` of 1. A lake: 0.12, 6 and 0.5. The
  sea: 1.2, 12 and 0.7.
- `waves` is the height of the large ones in metres: 0.001 in a puddle, 0.02 in a pond, 0.3 in a lake
  with wind and 3 in the open sea. `direction` is where they go, along x and z.
- `flow` is how many metres per second the water of a river goes. Turn the entity a little for its
  slope.
- `clarity` is how many metres of water things are still seen through: 0.5 in a muddy river, 20 in a
  clear sea. The sun draws bright lines on the bottom.
- `foam` goes from 0 to 1: at the shore, around what crosses the water, and where waves break.
- Put the bottom, the shore and what floats as other entities. The water shows them bent, and reflects
  what the picture shows, the `room` or the `sky`. In the open sea, give `ground` of the `sky` the
  colour of its `horizon`.
- The camera can go into the water, and from outside its sides look as if they were of glass, which
  suits an aquarium or a game seen from the side.
- The colour of deep water is dark: [0.03, 0.12, 0.12] in a clear lake, [0.02, 0.08, 0.12] in the sea.
- Nothing floats or gets wet by itself: the rules, or `physics` with `"sensor": true`, decide what
  water does.
  Reflections look clean when the level has a `look`; without it they have some grain.

## Liquids and sand in 2D

`substances` describes what flows or piles up, and `pool` is the box of an entity in which they move. It
needs `"physics": {"space": "2d"}`.

```json
"substances": {
  "water": {"density": 1000, "color": [0.02, 0.16, 0.22], "clarity": 2.2, "shine": 0.9, "foam": 0.8},
  "sand": {"density": 1600, "friction": 0.65, "color": [0.62, 0.42, 0.19], "grain": 0.7},
  "lava": {"density": 2600, "viscosity": 900, "cohesion": 15, "color": [1, 0.17, 0.015], "light": 2.2,
           "turns_into": {"water": "rock"}},
  "rock": {"density": 2500, "friction": 1.2, "cohesion": 9000, "color": [0.03, 0.03, 0.03], "grain": 0.9}
}
```

```json
{"id": "pool", "position": [8, 4.5, 0], "size": [16, 9, 1], "color": [1, 1, 1],
 "pool": {"cell": 0.1, "fill": [{"substance": "water", "position": [3, 2], "size": [4, 2]}]}}
```

- There is no kind of substance in the engine: the numbers make each one. `friction` is how steep it
  piles up, `cohesion` how much it holds without a slope, and `viscosity` how thick it is.
- The solid tiles of maps and every entity with `physics` that is not a sensor stop it, also after the
  rules change a tile. It pushes the entities with `"motion": "dynamic"`: those with less `density`
  float and the others sink.
- It goes into what `World::dig` takes out, to the sixteenth of a tile, and a wall as thick as two cells
  holds it. The pieces of `World::drop_loose` push it and float or sink by their `density`.
- `World::pour(id, substance, at, radius, speed)` pours into the free room of a ball; called in every
  tick it is a spring. `World::scoop` takes out what is in a ball, and `World::substances_at` tells how
  much of each there is, to know whether somebody swims or how full a tank is. All give square metres.
- What leaves the box is gone. Characters are walls for it: it does not push them.
- It moves 60 times per second, whatever the ticks are. What rests costs nothing.
- `clarity` is how many metres of it things are seen through, `grain` how much its grains differ,
  `shine` how much its edge shines, `foam` how white it gets where it is fast, and `light` how much it
  gives. What gives light gets a dark crust in patches.
- The time it takes grows with how much there is: 15,000 points, which are 37 square metres with `cell`
  0.1, take about 2.5 ms each time while they move. Twice the `cell` is a quarter of the points.

## Cloth and hair

Flags, curtains, capes and fur are described with a few numbers, and need no model or texture:

```json
"wind": {"direction": [1, 0, 0.2], "speed": 4},
"entities": [
  {"id": "flag", "position": [0.8, 3, 0], "size": [1.5, 1, 0.01], "color": [0.7, 0.05, 0.05],
   "cloth": {"held": "left"}},
  {"id": "cape", "position": [0, 0.95, -0.15], "rotation": [0, 180, 0], "size": [0.5, 1.1, 0.01],
   "color": [0.3, 0.02, 0.03], "cloth": {"fullness": 1.8}, "worn": {"by": "hero", "bone": "chest"}},
  {"id": "hair", "position": [0, 1.7, 0], "size": [0.19, 0.23, 0.21], "color": [0.06, 0.03, 0.01],
   "hair": {"length": 0.35, "curl": 0.3}, "worn": {"by": "hero", "bone": "head"}}
]
```

- A cloth is a sheet as wide and as tall as `size`, held by its `top`, its `top_corners`, its `left`,
  its four `corners` or `nothing`. A curtain has a `fullness` of 2. `stiffness` goes from 0, silk,
  to 1, thick canvas. It is matt, and a [`material`](#materials-of-the-game) makes it look as the game says:
  satin, velvet, a thin curtain that lets light through, images, emblems or holes. There
  `at.uv` goes from its upper left corner, `at.size` is what the sheet measures with its folds, and
  [examples/](examples/README.md) has one for these fabrics.
- `hair` grows from the ball that fits in `size`, which is not drawn: put it around the head of a
  model. Alone it grows everywhere, as fur. `length` is in metres. `stiffness`, `curl` and `tip_color`
  choose the rest, and `strands` how many hairs there are. With
  `guides` it is a hairstyle: up to 256 guide hairs that every hair follows. Each one has its `root`, the
  `points` that it is combed through, its `length_scale`, the `pinned_fraction` that stays as it is combed, the
  `radius` where hairs grow around it, and its `group`: a parting opens between two of them. A formula in
  the rules writes them, as in [examples/](examples/README.md), and the engine moves them.
- `worn` keeps it in the place that it has at the start beside another entity. With `bone` it also
  follows that bone in the picture; `check` lists the `bones` of each model.
- Both rest on what has [physics](#physics) and push nothing. `wind` moves them, and nothing stops it.
- To check them without a window, `capture` shows any tick, and `run --entity flag` adds `soft`: the
  corners `low` and `high` of the box around it, the speed of its `fastest` point, near 0 at rest, and
  how much its most pulled thread is `stretch`ed. Rules read the same with `world.soft_thing(id)`,
  change `body.cloth` and `body.hair`, and change `world.wind`.
- `gusts` of `wind`, from 0 to 1, is how much it changes from one moment and place to another. Without them a
  flag hardly moves.
- Limits: 16 entities with cloth or hair, a cloth of 50 metres a side, and hair of 2 metres.
- Without a material a cloth has one colour. It goes through itself.
- Its cost on a graphics card is not measured yet; `measure` tells the time without each one.

## The shape of the picture

Without `screen` or `pixels` every screen is filled. The camera sees the same height in all of them, so
a wider screen shows more of the level at the sides, even what the player should not see yet. `screen`
says the narrowest and the widest shape that the picture may have:

```json
"screen": {"narrowest": [16, 9], "widest": [16, 9]}
```

- With the same shape twice, as here, every player sees the same part of the level. With two shapes,
  such as `[4, 3]` and `[16, 9]`, the screens between both are filled: check the level with a `capture`
  of each shape.
- In any other screen the picture is as large as fits, with black bars around.
- `texts` and menus stay in the picture. The buttons and sticks of `touch` stay at the corners of the
  screen, over the bars too, where the thumbs are.
- Each level has its own `screen`. Rules cannot read the shape of the real screen, because the same
  inputs would then give another game in another device.
- With `pixels` there is no `screen`: the small picture already has one shape.

## Pixel art

A scene becomes pixel art with `pixels`, the size of a small picture. Everything is drawn there, 3D
models too, and each of its pixels is then shown as a square of whole pixels with black bars around. A window smaller than the small picture
shows its middle.

```json
"camera": {"position": [0, 0, 20], "target": [0, 0, 0],
           "projection": {"kind": "orthographic", "height": 11.25}},
"pixels": {"width": 320, "height": 180, "palette": ["#1a1c2c", "#b13e53", "#f4f4f4"]},
"sheets": {
  "hero": {"image": "art/hero.png", "cell": [16, 16],
           "animations": {"stand": {"cells": [0]}, "walk": {"cells": [1, 2], "ticks": 12}}},
  "rock": {"image": "art/rock.png", "relief": "art/rock_relief.png", "cell": [16, 16],
           "animations": {"wall": {"cells": [0]}}}
},
"maps": {"level": {"sheet": "rock", "legend": {"#": "wall"}, "rows": ["#..#", "####"]}},
"entities": [
  {"id": "level", "position": [0, 0, -1], "size": [4, 2, 1], "color": [1, 1, 1], "map": "level"},
  {"id": "hero", "position": [0, 0.5, 0], "size": [1, 1, 1], "color": [1, 1, 1],
   "sprite": {"sheet": "hero", "animation": "stand"}}
]
```

- Here a metre is `180 / 11.25` = 16 pixels, so a cell of 16 x 16 measures 1 x 1 metre. `check` warns
  when the pixels of an image would not all be the same size, and says the right `size`.
- **The only format is PNG.** A pixel less than half opaque is not drawn; the others hide what is
  behind. Give a different z to things that cross: the nearest to the camera wins. For soft edges and
  layers, see [drawings in high resolution](#drawings-in-high-resolution).
- `palette` limits the whole picture to those colours. Without it any colour is possible.
- `relief` is a normal map: with it the sheet receives the light of the `sun` and the lamps. `"lit": true`
  receives it without one, evenly. `"volume": 1` makes the relief from the drawing: see
  [volume from a flat drawing](#volume-from-a-flat-drawing).
- Positions stay exact in the rules. With an orthographic camera, the camera, sprites and maps are only
  moved to a whole pixel when they are drawn, so nothing shakes.
- Rules change what is seen with `body.sprite`: `sprite.play("walk", world.tick())` starts an animation
  unless it is already playing, and `sprite.flipped` turns it to the other side. An animation with
  `"once": true` stops at its last cell.
- `scene.maps` says the rules where each tile is when the game starts, with `TileMap::tiles`. With
  [physics](#physics) the tiles also collide. Rules [change them one by one](#tiles-that-change).
- Sprites and maps also work without `pixels`, with square pixels.
- Limits: a small picture of 1024 pixels a side, 256 colours, 64 sheets that take 256 MB together, and
  64 maps of 1024 x 1024 tiles in a scene file of 16 MB.

### Tiles that change

```rust
// The hero digs what is in front of it, and leaves a coin there.
if let Some((column, row)) = world.tile_at("level", front) {
    if world.tile("level", column, row) == Some('#') {
        world.set_tile("level", column, row, '.');
        let place = world.tile_centre("level", column, row);
    }
}
```

- `level` is the id of the entity with the map. A tile is a character of `legend`, or `.` for an empty one.
  What is seen, what collides and the light that it stops change together, and only for that entity.
- Saved games keep the changed tiles. `run` shows them in `changed_tiles` of the entity, as
  `[row, column, tile]`.

### Volume from a flat drawing

`"volume": 1` in a sheet gives relief to its drawings with nothing to prepare, in pixel art and with `smooth`:

```json
"sheets": {"dragon": {"image": "art/dragon.png", "smooth": true, "volume": 1, "cell": [512, 512],
                      "animations": {"stand": {"cells": [0]}}}}
```

- The drawing swells from its outline to its middle, dark lines and changes of colour are grooves, and what is
  lighter than its surroundings stands out. From 0 to 4: 1 is the natural one, and 2 is twice as steep.
- The sheet receives light as with `lit`: what looks to the front has the same light, what turns to the sun or to a
  lamp has more, and what turns away has less. A lamp may have the same z.
- Use it for characters, plants, rocks and objects. It looks wrong in a sky, a far landscape or a whole painting,
  because it does not know what is in front of what: leave those `lit`. Shadows painted in the drawing stay.
- A drawing cut at the edge of its cell goes on in the next tile, so it has no outline there.
- It cannot be together with `relief`. It is made when the level loads: about 40 ms for a drawing of 680 x 472
  pixels in one core of a server, and each drawing takes one core.
### Ground that breaks at any point

```rust
use forja_schema::Dig;

// The hero gets what the explosion took: the square metres of each tile of the `legend`.
let taken = world.dig("level", &Dig::Ball { middle: [3.0, -1.5], radius: 1.2 });
let stone = taken.get(&'#').copied().unwrap_or_default();
// A bridge, only where there was nothing.
world.fill("level", &Dig::Line { from: [4.0, 0.0], to: [9.0, 0.5], radius: 0.2 }, '#');
```

- `world.drop_loose("level", &hole)`, right after `dig` with the same hole, makes an entity of each piece that it
  left in the air, and returns their names. A piece falls, turns, collides and stops the light as it was, has the
  tag `loose`, and may be dug and dropped again. Other ground holds a piece, and so do the left, the right and
  the bottom of the map. One of more than 256 tiles stays, and what is as small as dust disappears.
- `Dig::Ball` is an explosion, `Dig::Line` a tunnel or the cut of a beam, and `Dig::Shape` the inside of any
  closed line. All are in metres of a level seen from the front, also when the map moves or turns.
- Each tile that is only partly there keeps how deep 16 x 16 points of it are. `World::is_solid_at` says whether
  a point is ground, and `World::tile` still says which one. `fill` never changes the character of a tile
  that has some ground.
- A thin platform goes whole, when the hole reaches the middle of its top.
- Saved games keep it. `run` shows how much of each tile is left in `dug` of `changed_tiles`, as
  `[row, column, share]`.
- What collides, what is seen and the light that it stops follow the edge of the hole in the same tick. In pixel
  art each pixel is there or not; a drawing with `"smooth": true` has a smooth edge. The light finds a round edge.
- `"rim": {"color": [0.4, 0.3, 0.25], "width": 0.12}` in the map multiplies the colours along the edge of what
  was dug, such as burnt earth. The width is a share of a tile, up to 0.25.
- Up to 12,769 tiles of an entity may be partly there; the ones after them are drawn whole
  ([debt E370](docs/debt/E370.md)).

## Drawings in high resolution

A sheet with `"smooth": true` is a drawing and not pixel art, and `paint` says how an entity goes over what
is behind. Both also work in pixel art, for example for a soft light, and nothing changes without them.

```json
"sheets": {"glow": {"image": "art/glow.png", "smooth": true, "cell": [256, 256],
                    "animations": {"still": {"cells": [0]}}}},
"entities": [
  {"id": "torch_light", "position": [2, 1, 0], "size": [3, 3, 1], "color": [1, 0.7, 0.3],
   "sprite": {"sheet": "glow", "animation": "still"},
   "paint": {"layer": 2, "opacity": 0.8, "blend": "add"}}
]
```

- `smooth` shows half transparent pixels as they are, and the drawing has no steps when it is larger or
  smaller than its cell or turned. Leave a clear pixel around each drawing. A side that is opaque up to the edge of
  its cell is cut straight, so that two pieces of a background side by side show no line between them.
- `layer` goes from -1000 to 1000. Higher layers go over lower ones whatever their z, and everything else, 3D
  things too, is in 0. In a layer, what is nearer to the camera goes over the rest. It also works for
  particles and labels. `texts` and menus are over everything.
- `opacity` goes from 0 to 1. `blend` is `over`, `add` for fire and light, `multiply` for shadows and stains,
  or `screen` for mist. Particles have their own in their effect.
- Rules change them with `body.paint`, for example `body.paint.opacity -= 0.01` to fade.
- For shadows, see [shadows in a flat level](#shadows-in-a-flat-level).
- What hides things as a whole costs less than what is mixed with what is behind: use `smooth`, `opacity` and
  other layers where they are seen.
- An image casts a shadow when it hides at least half of the light: with `blend` `over` and an `opacity` from 0.5.
- Limits: a smooth sheet shows up to 256 different cells.

### Drawings with thickness

With `"thick": true` in a sheet, its sprites are bodies cut out of a board: the drawing in front, the same behind,
and a side with the colours of its edge. The third number of the `size` of the entity is how thick it is, in metres.

```json
"sheets": {"fox": {"image": "art/fox.png", "smooth": true, "lit": true, "thick": true, "cell": [331, 400],
                   "animations": {"still": {"cells": [0]}}}},
"entities": [
  {"id": "fox", "position": [0, 0.85, 0], "size": [1.4, 1.7, 0.1], "color": [1, 1, 1],
   "sprite": {"sheet": "fox", "animation": "still"}}
]
```

- It is for a camera with perspective in a level with different z: the drawings hide each other and leave shadows on
  the rest, and fog and what `look` does with depth, such as `contact_shade`, work as with 3D things.
- Lines and colours stay as they were drawn. With `lit`, light only goes softly from the side that looks at it to
  the other. With a `relief`, each pixel takes the light of where it looks.
- From 0.05 to 0.15 metres are enough for a character or a tree. Pixel art looks best with a whole number of its
  pixels: 0.125 is two of them with 16 in a metre.
- Put the light of a lamp in front of its drawing. Inside of the thickness it lights from behind.
- Pixels less than half opaque are left out, also with `smooth`. What has a `paint`, tile maps and characters with
  bones stay flat.
- [examples/](examples/README.md) has a level made so, with the blur of a lens.

## Shadows in a flat level

In a level of sprites and tile maps, the light of a `lamp` with `flat_shadows` stops at the entities with
`blocks_light`: walls, ground, characters. The shadow has the shape of the drawing, in pixel art and in high
resolution.

```json
"sheets": {"cave": {"image": "art/cave.png", "lit": true, "cell": [16, 16],
                    "animations": {"back": {"cells": [0]}, "rock": {"cells": [1]}}}},
"sun": {"direction": [0, 1, 1], "color": [0, 0, 0], "ambient": [0.15, 0.17, 0.25]},
"entities": [
  {"id": "wall", "position": [4, 0, 0], "size": [8, 9, 0.1], "color": [1, 1, 1], "map": "wall", "blocks_light": true},
  {"id": "torch", "position": [0, 1, 0.3], "size": [0.2, 0.2, 0.2], "color": [1, 1, 1],
   "lamp": {"color": [6, 3.5, 1.5], "reach": 12, "flat_shadows": true}}
]
```

- `"lit": true` makes a sheet receive the light of the sun and the lamps evenly. Use it, a `volume` or a `relief` for all
  that must be dark in the shadows. A sheet without them keeps its colours. In the dark a lit sheet is black, so give
  the `sun` some `ambient`.
- Only x and y count: a background is in the shadow of a wall whatever the z of each. Leave `blocks_light`
  out for backgrounds and for what only decorates.
- Only pixels at least half opaque stop the light. What has an `opacity` below 0.5, or a `blend` that is not
  `over`, stops none.
- What casts a shadow is lit itself: a sprite whole, and a map up to one tile into the ground. A lamp inside
  something, such as the torch in a hand, lights out of it.
- `"softness": 0.3` in the lamp is its width in metres, and makes the edge of a shadow softer the farther it is
  from what casts it. Without it the edges are sharp, as pixel art wants. On a computer without a graphics card
  soft edges cost much more than sharp ones.
- `check` warns when nothing blocks the light, no lamp asks for it or no sheet receives it.
- Rules change `body.blocks_light`, for a door that opens, and `body.lamp`.
- `shadows` is another thing: it is for 3D levels, and costs more. Shapes and models receive these shadows but cast
  none. Water, smoke, fog and reflections do not receive them.
- A game without `flat_shadows` spends nothing on them. If only a rule makes such a lamp, put `flat_shadows` in
  `may_show` of the scene, or the picture stops for a moment when it comes.

### Light that bounces in a flat level

`"look": {"bounced_light": true}` in a level with something that has `blocks_light` makes the light bounce
across x and y: a torch gives the colour of a red wall to what is near it, and goes around corners and through
cracks. It works in pixel art and in high resolution, and needs no other option.

- The light from all sides, that of the `sun`'s `ambient` or of the `sky`, only enters through openings. A
  closed cave without lamps is black, so give it a lamp or something that shines.
- An entity with `blocks_light` whose sheet has no `lit`, `relief` or `volume` gives light of its own colours: lava, a
  crystal, a lit window. It needs no `lamp`, and casts no sharp shadows.
- Light goes a little into the ground and the walls, so that their edges are seen.
- Only sprites and maps with `blocks_light` stop it or send it back with their colour. A lit background gives some
  of its light to what is near. Puppets, shapes and models receive it but do not change it.
- What is smaller than about a hundredth of the height of the picture is not seen by it.
- Nothing is computed while nothing changes. When something does, the light goes to the new one in about an
  eighth of a second.

## Drawn characters with bones

A puppet is a character made of drawings that hang from bones. An arm, a tail or a cape is one drawing that
bends, a few poses make an animation, and the engine finds what goes between them. A sheet has the drawings,
in pixel art or `smooth`, each one alone with a clear background.

```json
"sheets": {"fox": {"image": "art/fox.png", "smooth": true, "cell": [256, 256],
  "animations": {"body": {"cells": [0]}, "leg": {"cells": [1]}, "eye": {"cells": [2]}, "eye_closed": {"cells": [3]}}}},
"puppets": {"fox": {
  "sheet": "fox", "height": 390,
  "bones": {"hip": {"at": [0, 118]},
            "thigh": {"at": [-9, 116], "of": "hip"}, "shin": {"at": [-9, 62], "of": "thigh"}},
  "parts": [{"name": "leg", "drawing": "leg", "at": [-9, 64], "bones": ["thigh", "shin"]},
            {"name": "body", "drawing": "body", "at": [0, 164], "bones": ["hip"]},
            {"name": "eye", "drawing": "eye", "at": [34, 272], "bones": ["hip"]}],
  "animations": {"walk": {"ticks": 96, "poses": [
    {"tick": 0, "turn": {"thigh": 28, "shin": -4}, "move": {"hip": [0, -5]}},
    {"tick": 48, "turn": {"thigh": -22, "shin": -14}, "drawing": {"eye": "eye_closed"}},
    {"tick": 72, "turn": {"thigh": 14, "shin": -52}, "move": {"hip": [0, 2]}, "drawing": {"eye": "eye"}}]}}}},
"entities": [
  {"id": "hero", "position": [0, 0.8, 0], "size": [0.7, 1.6, 0.2], "color": [1, 1, 1],
   "puppet": {"name": "fox"}, "animation": {"name": "walk"}}
]
```

- Everything is in pixels of the drawings, from the middle of its feet: x to the right and y up. `at` is always
  measured from the feet with the puppet at rest: for a bone it is the joint around which it turns, and for a
  part the middle of its cell. `turn` is in degrees, counter-clockwise, and moves all that hangs from the bone.
- `height` in pixels takes the height of `size` in metres, with the feet at the bottom of the box.
- `parts` go from the one behind to the one in front. A part with several bones, each one hanging from the one
  before, bends at their joints without getting thinner. `bend` says how softly: few pixels for an elbow and
  many for a tail. The two arms may be the same drawing, with a darker `color` for the one behind.
- A pose moves bones with `turn` and `move`, makes them larger with `scale`, across and up, and changes a
  `drawing`. It only names what changes; each bone goes on by itself to the next pose that names it, and at the end
  to the first one. `way` is `smooth`, `straight` for what turns evenly, or `hold` to change at once.
- `animation` of the entity works as that of [models](#animations): `body.animation` plays, mixes and repeats
  in the same way. Without it the puppet is at rest.
- `body.puppet` has `flipped`, to look to the other side, and `turn`, with degrees added to a bone, to aim or
  to look at something. They change in any tick.
- Rules read where a bone is: `world.bone("hero", "hand")` gives its `position` in metres and the `right` of
  its bone, to put a sword or a spark there or to know what a blow reaches. `run --entity hero` shows them all,
  so a movement is checked without a picture.
- Give a different z or layer to puppets that cross, or their parts mix.
- A sheet in pixels costs less than a `smooth` one. What is clear around a drawing costs nothing, but where
  many drawings are over each other each one costs its own.
- Limits: 64 puppets in a scene, and in each one 64 bones, 64 parts, 8 bones to a part and 256 poses to an
  animation.

## Controls

A game names what a player does: actions, such as `jump`, and axes, such as `steer`. `bindings.json`
says which keys, mouse, gamepad, wheel, pedals or joystick do it; `schema bindings` explains the
format and [the example](games/minimal/bindings.json) uses it: an axis takes a `source`, with its `deadzone`,
`scale` and `invert`, or `pedal` for one that rests at an end, or two keys, `negative` and `positive`. Gamepad buttons have the same names on
every brand. The controls of wheels and joysticks have numbers that depend on the model:
`devices --watch 10` shows them while somebody moves each one.

SDL knows most wheels by their maker and model. When yours appears as `joystick`, use `joystick:` in
the bindings, or set `SDL_JOYSTICK_WHEEL_DEVICES=0xVVVV/0xPPPP` with its USB numbers. No wheel or other
real device has been tried yet; the tests use simulated ones.

`touch` in the bindings puts round buttons and sticks on a touch screen, measured from its corners.
`play` draws them as light circles, and no real touch screen has been tried. A `label` says what each
one does, with a font of the scene: `"label": {"text": "\ue5cd", "font": "icons"}` puts an icon in the
middle of a button or on the knob of a stick, as large as fits. `capture --bindings FILE` draws them in
the picture, so that an agent sees where they are without a phone.

### Force feedback

`Game::forces` says what the player should feel after each tick: a push to a side, a spring to the
centre, a damper, friction, and rumble for gamepads. `run` shows it for the last tick,
so an agent can check it without a wheel; use an input log that ends at the moment of interest. SDL
drives the motors, on Linux and macOS with its own driver for the older Logitech wheels, and with the
system's for the rest.

- `play` uses half of the device's force unless `--force` says otherwise. **Start low with a strong
  wheel and keep the hands clear the first time.** `--reverse-force` is for a wheel that pushes to the
  wrong side.
- Forces stop when the game ends, and when another window is in use. Those of a wheel also stop by
  themselves half a second after the game stops responding; [debt](docs/debt.md) E12 and E13 say when
  that is not certain.
- On Linux the system must have a driver with force feedback for the wheel, such as `hid-logitech`
  or `hid-tmff2`, and let the user write to it. `devices` shows the forces that can be used; when it
  shows none for a wheel with a motor, look there.

## Values of the game

An entity may carry what only the rules understand, such as its health. The engine does not use it.

```json
{"id": "door", "tags": ["door"], "position": [0, 1, 0], "size": [1, 2, 0.2], "color": [1, 1, 1],
 "values": {"health": 3, "locked": true, "key": "gold"}}
```

- In the rules, `body.number("health")`, `body.flag("locked")` and `body.text("key")` read them, and
  `body.set("health", 2)` changes them or adds one. The readers give nothing for a value that is missing
  or of another kind.
- `run --entity door` shows them, and `verify` finds a difference in them.
- A misspelt name is not a mistake for the engine: a game that needs a value asks for it in `check_scene`,
  with `entity.values.get("health").and_then(Value::as_number)`.
- Limits: 64 for each entity, texts of 256 letters, and numbers up to 2^53 - 1. They
  are those of a scene: the rules may go beyond them.

## Promises of a game

A game may end well after it broke its own rules, such as a health that went below zero for one tick.
`run --promises FILE` checks what must always be true, before the first tick and after each one:

```json
{"format": 1, "promises": {
  "health_in_range": {"tag": "enemy", "value": "values.health", "at_least": 0, "at_most": 3},
  "coins_come_from_collecting": {"value": "coins", "changes": "only_up", "changes_with": "coin_collected"},
  "player_never_jumps_far": {"entity": "player", "value": "position.0", "most_change": 0.034}}}
```

- `value` is a place in what `run` shows, with dots: of the entity, of each entity with the `tag`, or of
  `state` when there is neither. `position.1` is the height.
- A promise keeps every condition it has: `at_least`, `at_most`, `one_of`, `changes` (`never`, `only_up` or
  `only_down`), `most_change` in one tick, and `changes_with`, the kind of event without which it stays as
  it is. `schema promises` explains them, and [the example](games/minimal/promises.json) uses them.
- A broken promise makes `run` exit with 1, whatever `--expect` says. The game is still played to its end,
  and `data.promises` has for each one how many values were `checked`, how many were `broken`, and the
  `first` of those: its tick, for `capture`, its entity, and the value before and after.
- An entity that is not there is not checked. A promise that never found its value gives a warning, because
  it is probably misspelt.
- In a new level the entities are others, so nothing is compared with those of the level before. The state
  goes on.
- Write the promises from what the game should do, not from what the rules do, and before the rules when
  possible.

## Faults of the physics

`run --physics` looks at every tick for what an agent would not see in the numbers of the end, and tells it in
`data.physics`: the `kind`, the entity, the first tick, for `capture`, and why, with what to do.

| Kind | What it means |
|---|---|
| `starts_inside` | It appears more than a tenth of its smallest side inside another thing, which throws it out |
| `inside` | It is that deep in another thing a second later: something much heavier presses it, or the rules put it there |
| `fell_out` | It falls below everything that could stop it |
| `trembles` | It goes back and forth for 4 seconds and stays in its place |

- Only things with the motion `dynamic` are looked at, and for `fell_out` also characters.
- Each kind is told once for each entity. The first 50 are shown, and `faults_total` counts them all.
- A game may want some of these, such as a hole to fall into, so they give a warning and do not change the
  exit code. The play and its hash are the same with and without it.
- To see how a level settles, play it with an input log of 10 seconds in which nobody presses anything.

## Levels

Each level is a scene. A scene names the ones that the rules can go to from it, which are files beside it:

```json
"levels": ["cave", "tower"]
```

- `world.enter("cave")` goes to `cave.json` when the tick ends. Everything is then as in that scene, except
  the state of the game, the count of ticks, the random sequence and the events. What its scene says that
  starts at a tick starts counting then.
- `Game::enter` prepares the new level. It sees the entities of the one before, to bring what goes on, such
  as the health of the player. What touches is found after it, so in it nothing touches and no ray hits.
- `world.level()` is the level entered last. Answers have it as `level`, and each change is an event
  `level_entered`, which can have a sound.
- The commands take the first scene, and read and check every level that it leads to. One input log goes
  through all of them, and `check`, `verify`, `capture` and saved games work in any. To try one level alone,
  give its own file.
- A name that the scene does not have in `levels` ends the game with an error.
- In a window, the levels that the present one names load while it is played, so that entering them does not
  stop the game. Name only those that come next. A browser loads each one when the game enters it.
- Limits: 100 levels, and 64 MiB of their files together.

## Huge maps

A map may be much larger than what fits in the game at once. `regions` is a grid of squares written as
text, as a tile map: each character is a file, and only the squares near the player are in the game.

```json
"regions": {"side": 100, "distance": 250, "around": "player", "corner": [-200, -200],
            "legend": {"f": "forest", "v": "village", "c": "castle"},
            "rows": ["ffff", "fvff", "f..c", "ffff"]}
```

`forest` is `regions/forest.json`, in a folder beside the scene. It has what is in one square, measured
from its middle, and may be in many places:

```json
{"format": 2, "entities": [
  {"id": "ground", "position": [0, -0.5, 0], "size": [100, 1, 100], "color": [0.2, 0.4, 0.1],
   "physics": {"motion": "fixed"}},
  {"id": "tree", "position": [12, 2, -30], "size": [1, 4, 1], "color": [0.1, 0.3, 0.1]}]}
```

- Models, sheets, maps, effects, fonts and all the rest are those of the scene. What must always be there,
  such as the player or a `pool`, goes in `entities` of the scene.
- During the game the entity has the name of its region before its id: `3_1.tree` is in column 3 and
  row 1, from 0. `world.bodies` and `ids_with_tag` only have those of the regions that are there, and
  `world.regions()` says which ones are. To count all the coins of a map, count them in the state.
- A region comes when it is `distance` metres or less from the entity `around`, or from the camera
  without it, and goes away half a `side` farther. Those nearer than half of `distance` come in the same
  tick, before anything moves, so who appears in another place finds the floor. The others come one in
  each tick.
- A region comes back as it was left: what was moved, changed or removed stays so. Nothing moves in it
  meanwhile, but what counts from a tick goes on: smoke that lasts 10 seconds has ended if the player
  comes back later. An entity that walks to another region belongs to that one from then on, and is
  never there twice. What fell into place by less than 5 cm counts as not moved.
- `by` of a `worn` names an entity of the same file. A cloth or a hair that comes back hangs again as at
  the start.
- An entity that the rules add stays forever, unless its id begins with the name of a region, such as
  `3_1.arrow_7`: then it goes away and comes back with the region where it is. Give it an id that was never used, because one
  that is away has its id too: `world.body_away("3_1.arrow_7")` says whether there is one.
- Put the floor of each region in its own file. What rests on the floor of the next region falls when
  that one goes away.
- `"plane": "wall"` is for a 2D level seen from the side: columns go along x and rows go down along y.
- `check` reads every region of every level and says the most entities that may be there at once.
  `schema region` explains the file, and answers of `run` have the `regions` that are there. Repeating,
  saved games and levels work as in any other game.
- The regions follow one entity, so a game with a `Game::SIGHT` cannot have them: there each player already
  has only what is near.
- The camera sees 1,000 metres at most. With a `fog` whose `visibility` is less than `distance`, nobody
  sees a region appear. Give the `ground` of the `sky` the colour of its `horizon`, because it is seen
  where the map ends.
- Places are exact to 4 mm at 50 km from the origin and to 1 mm at 10 km. Put the origin in the middle of
  the map with `corner`.
- Limits: 1,024 x 1,024 regions of 1 to 10,000 metres a side, a `distance` of 16 sides, 100 km from the
  origin, 1,024 files, and 10,000 entities there at once; all the other limits of a scene also count what is
  there at once. The files count in the 64 MiB of the levels.

## Menus

A menu is part of the scene, as its texts, and part of the game: an input log plays it.

```json
"fonts": {"sans": "fonts/sans.ttf"},
"menus": {"pause": {"font": "sans", "size": 0.08, "title": "Pause", "entries": [
  {"name": "go_on", "text": "Go on"}, {"name": "again", "text": "Start again"}]}}
```

- `color` is the colour of the entries and `chosen_color` the one of the entry that would be chosen. With
  `can_go_back` as false, the player has to choose.
- `Game::MENU_CONTROLS` says which actions of the game go up and down, choose and go back. Every device
  that is bound to them works.
- `world.open_menu("pause")` opens it. Until the player closes it, the rules do not run, nothing moves and
  `world.tick()` stands still. `Game::forces` and `Game::sound_loops` are not asked meanwhile;
  `Game::music` is.
- One of those actions that is held when the menu opens or closes does nothing until it is released. The
  others, and the axes, reach the rules as they are: if the button that chooses also jumps, use one action
  for both, or the player jumps on leaving the menu.
- In the first tick after it, `world.menu_choice()` says the menu and the entry; without an entry, the
  player went back. The rules decide what follows, such as opening another menu or `world.enter`.
- Input logs, events, `--tick` and saved games count the ticks of menus too: `world.ticks_played()`.
- The answers have the open menu as `menu`, with its entries and the one that would be chosen, and the rules read it with `world.open_menu_entry()`. The events
  `menu_opened`, `menu_moved`, `menu_chosen` and `menu_left` say what happened, and can have a sound.
- To open one in a new level, do it in `Game::enter`: `world.enter` takes away the one opened in its tick.
  When the game ends in the tick that opens a menu, it is seen but nobody can answer it: end it after the
  choice.
- The rules may change `world.menus`, for example to show a number in an entry.

## Saved games

```sh
cargo run -p minimal -- save games/minimal/scenes/arena.json \
    --inputs games/minimal/inputs/win.json --tick 200 --out middle.json
echo '{"format": 1, "ticks": 1000, "spans": [
    {"from": 0, "to": 40, "actions": ["right"]}, {"from": 40, "to": 280, "actions": ["up"]}]}' > rest.json
cargo run -p minimal -- run games/minimal/scenes/arena.json --from middle.json --inputs rest.json \
    --expect won
```

- A saved game holds everything that `World` does: entities, state, camera, texts, menus, tick and random sequence.
  The scene is still needed, for its models, maps and sounds. The events before it are only counted.
- It is JSON on one line. An agent may read it, or change it to try a situation without playing until
  there: `world.state` is the state of the game and `world.bodies` its entities.
  Some numbers take 64 bits, which JavaScript would change: edit it with something else, such as Python.
- The state of a game has to be readable too: `#[derive(Clone, Deserialize, Serialize)]`. A saved game is read back
  before it is written, and refused when something would be lost.
- With physics, what rests or slides may end a hair away from where it would have without stopping.
- A change of the state in the rules makes older saved games unreadable, unless the new field has a
  `#[serde(default)]`.

## Physics

A scene chooses 2D or 3D and its gravity, and each entity says what moves it:

```json
"physics": {"space": "2d", "gravity": [0, -9.81, 0]},
"entities": [
  {"id": "floor", "position": [0, 0, 0], "size": [20, 1, 1], "color": [0.2, 0.2, 0.2],
   "physics": {"motion": "fixed"}},
  {"id": "ball", "shape": "ball", "position": [0, 5, 0], "size": [1, 1, 1], "color": [1, 0, 0],
   "physics": {"motion": "dynamic", "bounce": 0.8}}
]
```

- `fixed` never moves, `dynamic` falls and collides, `kinematic` only follows its velocity and pushes,
  and `character` [walks](#characters).
  `schema scene` explains the other fields: `sensor`, `density`, `friction`, `bounce`, `turns`, `fast`.
- Rules write plain fields: `body.velocity` to walk or jump, `body.position` to teleport. Removing an
  entity from `world.bodies` or adding one is enough. After the rules of a tick, the physics move
  everything.
- An entity with a `map` collides with each of its tiles that is not empty, and nothing trips where two
  tiles meet. It must be `fixed`, or `kinematic` for a level that moves. Put what only decorates in
  another map without `physics`, and spikes or water in one with `"sensor": true`. All the maps that
  collide have 1,048,576 tiles together at most, also counting the empty ones, and two maps never
  notice each other.
- `"platforms": "="` in a map makes the tiles `=` of its `legend` thin: things stand on their top, and cross
  them from below and from the sides. A ray only finds them from above. What has `"drops": true` in its
  `physics` falls through them; rules turn it on in `body.physics` to drop down, and off when the
  platform is above the feet.
- `World::touching` and `World::began_touching` say what collides, and `World::cast_ray` what is on
  the way, such as the ground under the feet.
- Physics look for what touches before they move things, so these answers can be one tick late.
- `Game::step` runs before the physics of its tick, so it learns of a hit one tick later. Report hits in
  `Game::after_physics`, which runs right after them, and their sound comes one tick sooner.
- Nothing goes faster than 400 metres per second, and at 120 ticks per second only balls turn faster
  than 94 radians per second. Below 60 ticks per second collisions get worse.
- `fast` stops a small dynamic thing at a thin wall. It does not help against a wall that comes fast,
  nor when a rule sets a speed above 100 metres per second in every tick: give the speed once, or
  use `World::cast_ray` for a shot.
- A value that cannot be simulated stops the game and says which entity has it.

### Characters

A person or an animal, moved by a player or by the rules, has `"motion": "character"`:

```json
{"id": "hero", "shape": "capsule", "position": [0, 0.9, 0], "size": [0.6, 1.8, 0.6],
 "color": [1, 1, 1], "physics": {"motion": "character", "character": {"step": 0.3, "slope": 50}}}
```

- The rules give it a `velocity` along the ground in every tick; it has no friction, so it keeps the last
  one. It climbs steps up to `step` metres and ground up to `slope` degrees at that speed, goes down them
  without falling, goes along walls and slides down what is steeper. `character` may be left out: those
  are the usual values.
- Gravity changes `velocity.y`. To jump, set it when `World::ground_under(id)` finds something: it says
  which entity is under the feet and where the ground faces, also for a `dynamic` one.
- After a tick, `velocity` is what the character walked, without what a wall stopped nor what a lift under
  it added. A character that is stopped has less than the rules gave it.
- It pushes `dynamic` things with the strength of its own weight, its `density` times its volume. Nothing
  pushes it but what a `kinematic` one or another character moves into it, and never through something
  `fixed`.
- A `capsule` turns round corners softly; a `box` suits levels made of square tiles. Something round also
  goes over an edge lower than its curve, whatever `step` says.
- It leaves a gap of 5 millimetres to everything.

[The lift example](games/lift/src/lib.rs) plays a 2D and a 3D level with the same rules:

```sh
cargo run --release -p lift -- play games/lift/scenes/full.json --bindings games/lift/bindings.json
```

### Things that break

A box, a ball or a capsule with `breaks` breaks into pieces that fall, roll and pile up:

```json
{"id": "window", "position": [0, 2, 0], "size": [0.05, 2, 2], "color": [0.6, 0.8, 0.9],
 "physics": {"motion": "fixed"},
 "breaks": {"pieces": 24, "hit_speed": 3, "lasts": 10}}
```

- It breaks by itself when a hit is as strong as `hit_speed`, in metres per second: about how fast it
  has to hit the floor. What falls from a height of `h` metres hits at the square root of `19.6 * h`:
  3 is half a metre and 6 is almost two. A light thing hits a heavy one with less, and
  one with `bounce` up to twice as strong. Without `hit_speed`, only the rules break it.
- A `kinematic` thing does not hit what is `fixed` or `kinematic`: there the rules break it.
- The rules break it with `world.break_apart("window", Some(point))`, for a shot or an explosion, and
  get the ids of the pieces. Pieces are smaller near `point`.
- The thing is removed with the event `broke`, which `run` shows and a [sound](#sound) can follow.
- Each piece is a dynamic entity, such as `window-piece-0`, that goes on with the movement of the whole.
  In the rules, `body.piece` tells which one it is. It has no tags or values and does not break again.
- `lasts` is the seconds until the pieces are removed; they shrink in the last half second. Without it
  they stay.
- The same game always breaks in the same way, on every system. In 2D, the cuts go along z.
- Limits: 64 pieces for each thing, 12 unless it says otherwise, and 10,000 in a scene. `check`
  refuses `breaks` in what is larger than a dynamic entity can be, and in models, sprites and maps.

## Sound

`sounds.json` says which files are heard when the rules report an event, and which music repeats;
`schema sounds` explains the format and [the example](games/minimal/sounds.json) uses it. The rules
do not change: `world.emit("coin_collected", &coin)` is enough. Report the event before removing its
entity, and the sound comes from its side of the screen.

```json
"events": {"coin_collected": {"files": ["sounds/coin_1.flac", "sounds/coin_2.flac"], "volume_db": -3}}
```

The `files` of an event take turns, so that a frequent sound does not tire.

A sound that lasts, such as an engine, is a loop. `Game::sound_loops` says after each tick which there
are, as `Game::forces` does with the wheel:

```rust
fn sound_loops(&self, world: &World<Race>) -> Vec<SoundLoop> {
    let (entity, value) = ("car".to_string(), world.state.engine_turns);
    vec![SoundLoop { sound: "engine", entity, strength: 0.5 + world.state.gas / 2.0, value }]
}
```

```json
"loops": {"engine": {"fade": {"from": 5, "to": 80}, "layers": [
  {"file": "sounds/engine_slow.flac", "at": 1000}, {"file": "sounds/engine_fast.flac", "at": 5000}]}}
```

- It starts when it appears, follows its entity, strength and value without clicks, and fades out in
  0.05 seconds when it is no longer there. The end of its file must continue at the start.
- `at` is the value a layer was recorded at: at twice that value it sounds twice as fast and high.
  Between two layers both are heard. One layer is enough for a wind; an engine needs several.
- `run` shows the loops of the last tick, none once the game has ended, and `listen` for how many ticks each was heard.
- The one in `music` repeats during the whole game. For more, name them in `tracks`, as
  `"tracks": {"battle": {"file": "sounds/battle.flac"}}`, and give in `Game::music` all that play now, such
  as `vec![MusicTrack { track: "battle", volume: 1.0, seconds: 2.0 }]`. The one in `music` is called `music`.
  A track starts when it appears, takes `seconds` to reach each new `volume`, and fades out in that time
  when it is no longer there. At volume 0 it goes on in silence. Those that start in the same tick stay in
  step. `listen` says for how many ticks each was heard.
- `play --music-volume 30 --effects-volume 80` sets the two groups, in percent; events and loops are
  effects.
- There is one format: FLAC at 48 kHz, mono or stereo. It loses nothing, starts at once, repeats
  without a gap and is what most devices play without converting it. `check --sounds` says how to
  convert any other file with FFmpeg.
- An agent checks the sound without speakers: `listen` writes the same mix a player hears, and
  answers with its loudest peak and with the sounds that never played. [Its analysis](#analysis-of-the-sound)
  says the rest.
- `play` prepares 128 frames at a time, 2.7 ms at 48 kHz, if the system allows it. `--sound-buffer 64` is
  sooner still; use 256 or more when the answer says that the sound was late or cuts are heard.
  In a browser the default is the least that it finds safe, about 10 ms; a number asks for less or more, and
  Chrome obeys also when cuts follow. There the answer has `delay_ms`, what the browser says that a sound
  takes to be heard, and `late_mixes` is `null` in those that do not count cuts.
- When too many sounds coincide the whole mix gets quieter for a moment instead of clipping. It begins 3 ms
  before the peak, which it knows because the recordings are in memory: no sound is delayed for that.

### Headphones

With `--headphones`, `play` and `listen` make each event and loop come from its side as around a head: the
farther ear hears it up to 0.7 ms later, and its high tones duller. The nearer one hears it with no delay,
and a sound from the front does not change. Use it only with headphones: with speakers each ear hears both
sides. It tells left from right, but not front from back or above from below. The music does not change.

### Occlusion and air absorption

Two switches in `sounds.json` make events and loops lose what they lose in the world:

- `"occlusion": true`: what the physics of the scene find solid between the player and the sound leaves little
  more than its low tones. A sound gets clear little by little as it comes out from behind a corner.
- `"air_absorption": true`: the air takes the high tones of what is far: 4 decibels at 8 kHz from 50 metres,
  almost nothing near.
- `fade` still says how loud a sound is at each distance. The music does not change, and nothing is delayed.

### Ducking of the music

`"music_ducking_db": 8` in `sounds.json` is the most that the music gets quieter when an effect needs it to be
heard. It only does so in the tones where both coincide, and only as much as is missing: the rest of the music
goes on as it was recorded. Without it the music never changes.

### Analysis of the sound

`listen` answers with `analysis`, and turns what can be mended into a warning that says how:

- `integrated_loudness_lufs` and `max_momentary_loudness_lufs`: how loud the whole and its loudest 0.4 seconds
  are, as studios measure it (ITU-R BS.1770). `true_peak_db` is the highest point of the wave, also between two
  samples.
- `masked_events`: each kind of event that nobody notices, how many `times` of its `total`, the first tick, what
  covers it (`masked_by`) and how much louder it should be (`needed_boost_db`), or `null` when it makes almost no
  sound by itself.
- `file_issues`: recordings with `leading_silence`, an `abrupt_end` that clicks, a `loop_discontinuity` where they
  repeat, or `clipping`.

It measures; it does not say whether a sound suits the game.

### Echo of a room

An entity with `"room": true` can have an echo, which `sounds.json` gives by its id:

```json
"echoes": {"hall": {"walls": "stone"}, "bedroom": {"walls": "wood", "volume_db": -6}}
```

- `walls` is `tile`, `stone`, `wood` or `cloth`, from the longest echo to the shortest. How long it lasts and
  when it comes back follow from the size of the box: nothing has to be computed before.
- It is heard while the player hears from inside the box: the camera, or what it looks at when far things
  do not look smaller. In the smallest one, when a room is inside another. A camera above a room hears none.
- Events and loops have it, and the music does not. The sound itself is neither changed nor delayed.
- `listen` says in `echoes_heard_ticks` for how long each was heard. A game without `echoes` sounds as
  before, to the last bit.
- All sounds share the echo of the place where the player hears, wherever they come from.

The sounds of the example were made by a program for this repository and have its license.

## Fast builds and final builds

| Build | Command | For |
|---|---|---|
| Development | `cargo build` | Making the game. Libraries are optimized once; after that only your change is compiled |
| Final | `cargo build --release` | Shipping it. Everything is optimized together, which is slow |

Both builds play the same: the tests compare the same recorded result in each.

### Computers

A player opens a game without writing a command. When its program starts without arguments, it reads
them from `arguments.txt` in its own folder, one in each line, and finds its files from there:

```text
play
scenes/arena.json
--bindings
bindings.json
```

So a package is a folder with the final program, that file, and the scenes, models and sounds.

### What players can see

A final program has no names of functions, and `package_*.py` leave out of a package what only serves to
make the game. On a computer nothing packs the game yet: build it with the options that
`python3 scripts/published.py options GAME` gives as a list in JSON, copy the files, and run
`python3 scripts/published.py files FOLDER` on the copy.

- The program does not tell the folders of the computer that built it. A panic still says its file and line,
  such as `src/scripts.rs:12:5`.
- It only does `play`, and `check` to try the package: the others are left out with the feature
  `for_players` of `forja-cli`. Use a build without it for `run`, `capture`, `bot` and the rest.
- Materials (`.wgsl`) have no comments, and short names in place of those that only they use. They
  look the same. A mistake is easier to read in the originals: run `check` there first.
- `inputs`, `promises.json`, `*.md` and hidden files stay out, unless the command line of the package names
  them.

It hides nothing from who insists, and scenes, models and sounds are there to be read (E360). Keep keys and
secrets out of a game, and what must not be cheated on a server.

### Android

`python3 scripts/package_android.py GAME --id com.example.game --out game.apk -- play SCENE --bindings FILE`
packs a game of `games/` with its files, for Android 9 or later. It needs Linux x86-64,
the Android SDK and NDK, and a JDK. The package is signed for tests, not for a store (E50), and no real
phone has been tried (E31).

### iPhone and iPad

`python3 scripts/package_ios.py GAME --id com.example.game --out Game.app -- play SCENE --bindings FILE`
packs a game of `games/` with its files, for iOS 15 or later. It needs a Mac with Xcode and CMake.
Add `--target aarch64-apple-ios-sim` for a simulated iPhone, and `--every-command` to keep `capture` and the
others. The package is not signed by anybody, and a
real iPhone or iPad refuses it until it has the signature of an Apple account (E92).

### Browsers

`python3 scripts/package_web.py games/GAME --out FOLDER -- play SCENE --bindings FILE [--sounds FILE]`
makes a folder with the page of the game, for any web server that gives it with `https` or from
`localhost`. The first argument may also be the folder of a project outside this repository. `--debug`
builds sooner a larger and slower game, which keeps every command. The script says what is missing to run it.

`python3 scripts/play_web.py FOLDER --hold KeyD:0:2 --picture last.png -- play SCENE --bindings FILE --ticks 300`
plays it in a Chrome without a window, with keys and fingers, saves the last picture and prints the
answer of the game. After the last `--` go the same commands as on a computer, which need a package made
with `--debug`, but for `check` and `play`: `schema`, `check`, `run`,
`verify`, `capture` and `play`. The others only work on a computer.

- The browser needs WebGPU. Without it the page says so. There is no second way to draw, because it
  would look different.
- `run` gives the same answer, with the same hash, as on a computer.
- `--from` goes on from a saved game that is in the folder of the game. `save` only works on a computer.
- `capture` leaves its picture in the page and writes no file: `--picture` of the script saves it.
- The game fills the page, so `--width` and `--height` do nothing, and it never closes by itself: Escape
  is one more key. `--fullscreen`, a captured mouse and, in most browsers, the sound start when the player
  first presses something.
- It stops while its tab is hidden, unless others [play in it](docs/network.md#connections). Gamepads shake; no
  browser gives force feedback for wheels.
- All the files of the folder of the game arrive before it starts, so leave out what it does not use.

## Where things are

| Path | What |
|---|---|
| `crates/forja-schema` | Scene, input, bindings, sounds and promises formats, limits and diagnostics |
| `crates/forja-core` | World, fixed ticks, seeded randomness, replay check |
| `crates/forja-files` | Reads the files of a game, from the disk or from those that a page brought, and keeps on the disk what the engine would work out again |
| `crates/forja-assets` | Reads 3D models, their textures and PNG images |
| `crates/forja-pieces` | Cuts a shape into the pieces it breaks into |
| `crates/forja-matter` | Liquids and grains that flow, pile up and push things, in 2D |
| `crates/forja-work` | Shares work out among the cores of the processor |
| `crates/forja-puppets` | Where the bones of a drawn character are, and how its drawings bend |
| `crates/forja-physics` | Collisions and movement; the only crate that uses Rapier |
| `crates/forja-net` | One game played from several places; it opens no connection |
| `crates/forja-connect` | Encrypted connections between the computers that play; the only crate that opens any |
| `crates/forja-render` | Pictures, in a window or without one; the only crate that uses wgpu |
| `crates/forja-judge` | The right light of a picture, computed slowly in the processor, to compare with, and what fails when pictures follow each other |
| `crates/forja-audio` | Decodes, places and mixes sound; the only crate that uses Kira |
| `crates/forja-station` | The mix as a program of its own, for the thread of a browser that feeds the speakers |
| `crates/forja-platform` | The window, the input devices and the speakers; the only crate that uses SDL, the page of a browser and `unsafe` |
| `crates/forja-cli` | The commands above, for any game |
| `android` | What a package for Android adds to a game |
| `ios` | How SDL is built for iOS, and the finger that tests a game there |
| `web` | The page of a game in a browser, and its thread for the speakers |
| `games/starter` | A project without a game, which ForjIA copies to start a new one |
| `games/minimal` | The example: collect the coins, avoid the guard |
| `games/lift` | Physics: ride the lift, push the crates, in 2D and in 3D |
| `examples` | [Fabrics, hairstyles, a drawn look, smoke and water](examples/README.md) that a game copies and changes |
| `scripts` | The checks of each CI level, the packages for each system and the tools that prepare files |
| `docs` | Why the engine is as it is, what it promises, its limits and its plans |

How the parts fit and why: [docs/architecture.md](docs/architecture.md). Systems and graphics rules:
[docs/platforms.md](docs/platforms.md). What every change keeps, the security model and the checks:
[docs/FOUNDATIONS.md](docs/FOUNDATIONS.md).

To contribute, read [CONTRIBUTING.md](CONTRIBUTING.md). Report vulnerabilities as
[SECURITY.md](SECURITY.md) says.

## License

[Apache-2.0](LICENSE). Keep the [NOTICE](NOTICE) in derivative works.
