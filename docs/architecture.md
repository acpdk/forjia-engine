# Architecture

The person who asks for the game does not open the engine. An AI agent does, so every part is
something it can write as text and check by itself.

```text
scene.json + inputs.json ──► forja-schema: parse, validate, explain mistakes
                                   │
rules of the game (Rust) ──► forja-core: one step per tick, events, hash ◄──► forja-physics
                                   │ read only
models (.glb), images (.png) ──► forja-assets ──► forja-render: picture of a tick
                                   │
                             forja-cli: one JSON answer per command

events and loops of a tick + sounds.json ──► forja-audio: mix ──► speakers, or a file with `listen`

bot: a program that holds controls ◄──► the same step, one JSON line each way
play: devices ──► forja-platform + bindings.json ──► the same step ──► window
      an editor ──► orders: pause, step, resume, close ──► the same play ──► where it is, and what is clicked
```

Dependencies go one way: `schema ← pieces ← physics ← core`, `pieces ← render`,
`schema ← puppets ← core`, `puppets ← render`, `schema ← platform`,
`schema ← audio ← station`, `core ← net`, `files ← assets ← render ← judge`, `files ← audio`, and `cli`
joins them all but `station`, which is a program of its own. `work` depends on no other crate of the
engine, and `assets`, `pieces`, `physics`, `core` and `net` use it. The rules of a game only use `forja-core` and `forja-schema`; wgpu, SDL and Kira are linked
by the commands.

## Decisions

| Decision | Why |
|---|---|
| Scenes and inputs are JSON with a schema | Every model writes it, and each mistake has a place, a cause and a fix |
| What a game promises is a text file with a few conditions, checked by `run` in every tick, not code | The end of a play hides most mistakes of the rules; a file needs no compiling, says what broke without running a debugger, and cannot repeat a mistake of the rules by calling them |
| No editor | Nobody would use it; the commands do its work |
| Fixed ticks, all state in `World`, ordered maps | The same files always give the same game, so a failure can be repeated and located |
| 120 ticks per second unless the game says otherwise | An input waits for the next tick: 8.3 ms at most, against 16.7 ms at 60 |
| Window and input use SDL3, not winit | One library covers window, controllers, wheels and force feedback; winit has no controllers |
| SDL is built from source and linked into the game | The game does not depend on the version the player has |
| `play` reads the devices right before each tick, and draws on another thread | A slow picture never delays the input or the rules. An older picture that was not drawn in time is dropped |
| `play` shows 60 pictures per second, or more if the game or `--fps` asks for them, and none is torn, unless `--tear` asks for it | What stays equally long looks smoother than what is sometimes faster |
| The player chooses among three quality modes and nothing else about quality; `play` does the rest while the game goes on | Nobody has to know what a computer can do, and an agent has no menu of settings to write |
| A picture is chosen and drawn as late as is safe, by what the last 5 seconds left free, and never more than one ahead | Waiting for the screen would otherwise show input up to one refresh older |
| A device that does not reach 60 pictures per second first shares out far shadows, reflections and bounced light between pictures, and then draws fewer pixels, never less light or fewer things | The game looks the same everywhere, and a stutter is seen more than a softer edge |
| The ticks move by 0.5% at most to be ready just before each picture | Every picture then goes on by the same number of ticks, with input that is new. Nothing in the game changes: only when each tick is played |
| A picture is finished in a texture of the engine and then copied to the window | Colours do not depend on the format the window offers |
| Pictures show the last tick, without smoothing between two | Smoothing would show the past |
| A press shorter than a tick holds its action for one tick | A quick press is not lost; two presses within one tick count as one |
| The rules say what the player feels after each tick, as plain numbers | They stay deterministic, and an agent reads the forces without a wheel |
| A force of a wheel lasts half a second and is renewed while the game goes on | A game that hangs lets go of the wheel |
| Sounds follow the events of the rules, in a text file | An agent adds or changes them without touching the rules, and they can never change the game |
| The rules give the whole list of loops after each tick, instead of starting and stopping them | Nothing can be left playing by mistake, and an agent reads in `run` what is heard |
| Kira mixes and SDL sends the mix to the speakers, instead of Kira's own output (cpal) | SDL asks Windows for its short shared buffers, which cpal 0.18.2 does not; it speaks to PipeWire without a library the player must have, and it is already in the game |
| In a browser the whole mix is made by a second program on the sound thread, which the game tells what to play | That thread shares no memory with the page without headers that many web servers do not let it set. A slow picture then neither cuts the sound nor delays it, and the mix is the same bit by bit |
| Sound has one format, FLAC at 48 kHz, and is whole in memory | An agent converts any file once and there is nothing to choose; playing one reads no file and converts nothing, and `listen` writes the same mix that `play` makes |
| The echo of a room is a network of delays between its six walls, and not a recording or a search for the way of each sound | It needs only the box of the room and what its walls are of, lasts as in a real one, takes 0.5% of the time of the sound thread, and gives the same bits on every system |
| Direction in headphones is a round head in a formula, and only when the player asks for it | It is small, equal on every system and needs no recording of real ears, which fit each person in another way; with speakers it would harm the sound |
| Each sound is made 3 ms before it is heard, and the limiter knows what comes | Every recording is in memory, so the mix gets quieter before a peak without delaying any sound, not even the one that starts now |
| A loop that changes its height is read with a windowed sinc of 32 samples | With the four of Kira, tones above 6 kHz got others that are not in the recording |
| Rules get actions and axes by name, never a device | A game works with every device, and the input log records the same thing whoever plays |
| The rules read what each player does by number and know nothing of a network. A game can be copied while it is played, and the copy goes on to the same bits | A game for several is written and tested as one for one player. What was guessed of a player far away can then be corrected by playing the last ticks again |
| Over a network only what the players do is sent, to a server that decides, and each computer plays the rules a little ahead of it | The rules already give the same bits everywhere, so nothing has to be marked to be sent, a game takes a few kB per second and what a player does shows at once. [network.md](network.md) says what it does not do well |
| Rules are Rust, not a script | The compiler finds mistakes before the game runs; a change to the rules rebuilds in under a second (0.4 s measured on 4 cores with the example) |
| Each game is its own program that calls `forja_cli::run` | The commands know the game's actions and state without plugins |
| ForjIA copies `games/starter` to start a project, and the project asks for this repository at one commit | CI compiles the starter with the engine, so both always fit; a game changes of engine only when somebody asks |
| One model format, GLB, with its textures inside | One file cannot lose its parts. Khronos defines it, and Blender and the generators of 3D models export it |
| The shaders of a level only have the lamps, shadows of the sun, rooms, fog and mirrors that it says that it may show. Those with everything are made in one thread some pictures later, and only what was not said uses them | They are ready sooner and each picture is less work, with the same pixels; a mistake in `may_show` costs a moment and never a wrong picture |
| What takes seconds to find out of a model, its parts with less detail and its cells for light, is kept in the folder of the user for such files, at most 1 GB, under a number made from all that it comes from, the code included | A level loads the second time without that work, and nobody has to prepare, name or delete a file: one that no longer fits is never found |
| Memory of the graphics card is asked for in blocks of 32 to 128 MB, and what a load no longer needs goes back to the system as it ends | With larger blocks up to half of the memory was reserved and empty, and a computer with little memory has to fit the game and the rest |
| A model is scaled evenly to fit in the `size` of its entity | The size that the rules use is the one that is seen, whatever unit the model was made in |
| The rules say which animation plays and since which tick; the pose is computed only to draw it | The state stays small and exact, any tick can be captured, and `run` plays without the models |
| A model that moves takes the height of its entity, not what fits in its box | The box is also what collides, and a person with the arms held out is much wider |
| Rules never read a model | A game plays the same without its models, and `run` does not load them |
| The sheets and tile maps of pixel art are text in the scene; only their pixels are a file, in PNG | An agent writes and corrects them, the rules can read where each tile is, and `run` opens no image |
| Shadows are drawn with the same shaders as the picture, seen from the sun | What moves a thing in the picture moves its shadow too |
| Everything is drawn as light, and one last step turns it into a picture | Glow and exposure need what is brighter than white, and the shaders of things do not know about them |
| Particles have no memory: their place is a function of the tick | They cannot change the game nor differ between two runs |
| A tile map is drawn as one image whose tiles the graphics card looks up | It costs the same with ten tiles as with a million |
| Tiles that rules change belong to the entity, as a list of what differs from its map | A scene never changes, two entities may share a map, and saved games and the hash only grow with what changed |
| Sprites and the camera are moved to a whole pixel only when they are drawn | The rules keep exact positions, and nothing shakes |
| What hides everything behind it is drawn first and from near to far, and only the rest is put in order and mixed | A game that asks for no `paint` nor `smooth` pays nothing for them, and its picture stays the same |
| Physics use Rapier, one library for 2D and one for 3D, from the same source file in `forja-physics` | A scene chooses with one word and the rules stay the same; both are always linked, which adds less than 0.1 s to a rebuild |
| Entities are the truth of the physics: rules write `position`, `velocity` or `physics` and the engine carries it to Rapier and back | There is no second set of objects to keep in step, and removing an entity is enough |
| In each step only what moves, and what the rules changed, goes to Rapier and back | Most of a level is still, and copying what did not change was most of what it cost |
| What trembles in its place for a second sleeps when nearly all that touches it is ready to | Rapier only puts whole groups to sleep, and in a heap of pieces there is always one that trembles: 1,000 at rest cost more than a whole tick |
| The tiles of a map that collide are joined in large boxes, and touches on a side that another tile covers are ignored | Things trip where two tiles meet otherwise, also with the voxels of Rapier. In 3D this needs the touches of each box apart, so Rapier does not join them; a map of a million tiles is ready in 0.1 s, or 0.5 s when no two tiles touch |
| A map collides in parts of about 4,096 tiles | Changing a tile only makes its part again: about 1 ms at worst, in a map of a million tiles |
| Each dug tile keeps how deep 16 x 16 points of it are, and collides as convex pieces between vertical cuts, joined in squares of 16 x 16 tiles | The same line serves what collides and what is seen. Only the squares near a hole are made again, and a map that nobody digs costs nothing more |
| A piece of ground that falls is an entity with the same map and a window of it | It keeps its drawing, its shape and what was dug of it without another file or another kind of thing |
| A push against dug ground counts only when its edges can push that way | Two pieces of the same ground touch each other, and what rolls from one to the next would trip on a corner that is not there |
| A platform lets things through by where they are and how they move when they touch it, not by a memory of who is crossing | A game that is saved while something crosses goes on in the same way |
| What breaks is cut when it breaks, by a few numbers that its pieces carry, instead of a file with the pieces | An agent only writes how many and how strong, pieces are smaller where it was hit, and the physics, the picture and the hash need no more than those numbers |
| Water, mud, lava and sand are one simulation with other numbers (`forja-matter`): points carry the matter, and one solver on a grid finds its pushes, its friction and the speed of the bodies in it together | A new substance is a few numbers and no code. That wood floats, stone sinks and heaps stay comes out of it, so there is no rule for each case that an agent has to know |
| Pieces are what is nearer to one point than to the others (Voronoi) | They have flat sides and no hollows, the shape that physics handle fast, and together they fill the whole. The cuts are written in `forja-pieces`, because no library that was found promises the same bits on every system |
| A character is moved by `walker.rs` with the contacts of Rapier, not with its character controller | That controller takes any slope as ground, mixes the speed of a lift with that of the character and uses shape casts, which were off by more than a millimetre in 1 of 8 slanted cases. The normals of the contacts were right in all of 400,000 |
| Paths are searched by trying steps with `walker.rs`, not on a navigation mesh made before | What it finds is what the character can walk, with any gravity, in 2D and in 3D, and doors and saved games need nothing. The crates that make meshes (rerecast, polyanya, landmass) only know ground in 3D or a flat plane, and their mesh has to be made again when the level changes |
| `forja-pieces` gives Rapier the sides of each 3D piece, and `forja-physics` its mass | Rapier can find both, but also in its deterministic mode it asks the system for some sines, and pieces fell in another way on Windows and macOS |
| The physics move after the rules of the tick | What the player does moves the entity in the same tick |
| Rapier runs in its deterministic mode, on several threads from 400 bodies that move in 3D and 2,500 in 2D, and otherwise on the one of the rules | It gives the same bits with any number of threads, so a pile of 5,000 costs about half with 4 cores and small games do not pay for waking anybody. One core is left to the pictures |
| The threads wait for work in `forja-work` instead of starting in every picture, and those of the physics do nothing else | To start them took longer than a small piece of work. Those of the physics go in step, so one that was busy loading a model would stop a tick |
| In a browser the engine runs without SDL, on `wasm32-unknown-unknown` and the one thread of the page, except for the mix | SDL needs Emscripten, whose graphics in wgpu are WebGL, without the compute shaders that the engine uses; threads need headers that many web servers do not let a page set |
| `play` is one `async` function for every system | A computer waits inside it and a page gives its thread back, and the game loop is written once |
| A page brings every file before the game starts | The rest of the engine reads files as on a disk, and nothing arrives late during the game |
| Connections speak WebTransport, in a crate that nobody needs | It is the only way that programs and browsers share to send packets without waiting for the lost ones, and it is encrypted. It brings about 100 crates, which a game for one player never compiles |
| wgpu stays in one crate | It had three major versions with breaking changes in 2026 |
| Libraries are optimized also in development | Physics or decoding code would be too slow otherwise; they are compiled once |

The techniques the graphics will use, and those left out: [graphics.md](graphics.md).
How an agent finds out where the light of a picture is wrong: [judge.md](judge.md).
How it finds out what flickers, jumps or leaves a trail: [motion.md](motion.md).

## Compared with an existing engine

Bevy would give graphics much sooner. It was left out because its frequent breaking versions and its
API would decide the design, and most of it serves an application with a window.
