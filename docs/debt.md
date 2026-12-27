# Known debt

| Id | What | Why | Severity | Removed in |
|---|---|---|---|---|
| E2 | Pictures are only tested with software drivers and the virtual graphics card of a macOS server, and no test compares the pictures of two systems | No computer with a graphics card in CI | High | 0.2 |
| E3 | The parsers have no fuzzing, and the logic has no mutation testing | First skeleton | Medium | 0.2 |
| E4 | No record of who audited each dependency (`cargo vet`) | There are about 230 crates to audit; vulnerabilities, licences and age are checked | Medium | 0.3 |
| E5 | `capture` opens the graphics device again for every picture | One picture per command is enough today | Low | 0.3 |
| E6 | `verify` plays twice in one program, so it misses a value read once from the computer, such as an environment variable | Clippy rejects the usual functions; two programs would need a different command | Low | 0.3 |
| E7 | Scene entities have no game-specific properties, such as health | No example needs them yet; an optional field keeps old scenes valid | Medium | 0.2 |
| E8 | Input and forces are only tested with simulated devices; no real wheel, gamepad or joystick was tried, so the side a wheel pushes to and how strong it feels are not confirmed (`--force`, `--reverse-force`) | None available | High | When somebody has one |
| E9 | `play` cannot save what the player did as an input log | An axis changes every tick, and a log holds 1,000 spans | Medium | 0.2 |
| E10 | The delay from an input to its picture is not measured | It needs marks from the screen driver | Medium | 0.2 |
| E11 | On Windows and macOS the game stops while the window is dragged or resized | The system keeps the main thread busy; Linux is not affected | Low | 0.3 |
| E12 | A gamepad keeps shaking for up to 65 seconds when the game stops responding, and no test checks rumble | SDL only ends rumble while the game reads events | Medium | 0.3 |
| E13 | With SDL's own driver for older Logitech wheels, a force may stay on when the system kills the game | That driver sends the end of a force from the game's own process; `SDL_JOYSTICK_HIDAPI_LG4FF=0` uses the system's driver instead | Medium | When somebody has one |
| E14 | `Body::overlaps` compares the boxes as if they were not turned, and treats balls and capsules as boxes | `World::touching` answers it exactly in a scene with physics | Low | 0.3 |
| E15 | A ball or capsule costs about 15 times more to draw than a box with the software driver: 10,000 balls take half a second at 640x360 in a development build | They have no index buffer | Low | 0.3 |
| E16 | Sound is only tested with SDL's simulated speakers, and by hand with PipeWire and a virtual device on Linux; the delay until it leaves real speakers is not measured | No sound card in CI | High | 0.2 |
| E17 | Music is whole in memory: 23 MB per minute at 48 kHz, and a compressed file is decoded before its length is checked | It never waits for the disk; 1,200 seconds of sound are accepted | Medium | 0.3 |
| E18 | No echo, and a sound does not get higher when its entity comes closer (Doppler) unless the rules change its value | Events, loops and music come first | Medium | 0.3 |
| E19 | Position is only left, right and distance; headphones do not tell front from back | It needs a filter shaped like a head (HRTF) and its measurements | Medium | 0.3 |
| E20 | Speakers connected after a game that started without any are not used | SDL only moves sound that is already playing | Low | 0.3 |
| E21 | A tick in which thousands of entities hit each other for the first time takes several times longer than the others: 4.4 ms with 1,000 in 3D and 76 ms with 10,000, on one core of a server | One thread keeps the result the same everywhere | Medium | 0.3 |
| E22 | A `fast` ball of 5 cm crosses a wall of 2 cm that is not `fixed` at 300 metres per second in 3D, and a rule that sets the speed in every tick can push a ball through any wall from about 200 | Rapier looks ahead once per tick; `World::cast_ray` does not miss | Medium | 0.3 |
| E23 | Rules that put thousands of dynamic entities in the same place during the game exhaust the time and the memory | Every pair that touches is kept; a scene that starts like that is refused, but the rules are trusted | Medium | 0.3 |
| E24 | Further than 10 km from the centre small entities sink into the floor and jitter | Positions are 32-bit floats | Low | When a game needs it |
| E25 | A scene where solid metal of 1 km starts inside things of 1 cm can stop the game with an error that names the entity: 35 of 40,000 scenes made at random from the extremes | Such masses do not fit together in 32-bit floats | Low | When a game needs it |
| E26 | Morph targets, such as the expressions of a face, are left out, and `check` lists them in `ignored` | Bones first | Medium | 0.3 |
| E27 | Every model of the scene is loaded before the game starts, and textures are not compressed in the graphics card | The scenes are small; a 2048 x 2048 texture takes 21 MB | Medium | 0.3 |
| E28 | Metal reflects the sky but not the things around it, and without a sky an even light | They need more passes over the picture | Medium | 0.3 |
| E29 | See-through triangles of one model are not sorted between them | Sorting is by entity, which is enough for glass and leaves | Low | 0.3 |
| E30 | A small model with millions of triangles on top of each other takes minutes with a software driver, and nothing stops it | The time depends on the graphics card; the triangles of a picture are limited | Medium | 0.3 |
| E31 | Touch buttons have no text or drawing that says what they do, and stay in view when the player uses a gamepad; a touch screen unplugged during a press leaves it held until the window loses focus, and no finger can drag to turn a camera. No real phone has been tried, and iOS has no package | Computers first | Medium | 0.3 |
| E32 | On Windows, macOS and Wayland no test opens a real window, plays with the keyboard or hides the game. On Wayland a hidden game pauses only if the desktop reports it, seconds later in GNOME | The test uses `xdotool`, which only works with X11 | Medium | 0.3 |
| E34 | A slow device cannot lower the resolution of the picture | Nothing needs it with these scenes | Medium | 0.3 |
| E35 | Equal results on Windows, macOS and ARM64 are only tested in development builds | A final build is slow to compile on each system | Medium | 0.3 |
| E36 | A sound list can name a `.flac` file outside its folder, with `../` or a link | Models already refuse it; the shared check is missing. The file is only decoded and played | Low | 0.2 |
| E38 | Only 16 lamps cast shadows in one picture, and only 128 light it; when there are more, the shadow of one appears as the camera comes near. Each map is drawn again when something moves in it, with all that it shows, and their edges are equally sharp at any distance | Six maps for each lamp share one atlas of 24 MB; keeping apart what never moves would need a second one | Medium | 0.3 |
| E41 | The shadow of something much closer to the sun than what receives it is as sharp as a near one, and its edge has steps when the camera is very close | The maps have 1024 pixels a side, which fits in phones | Low | 0.3 |
| E42 | The fog has one colour: the sun does not light it, it makes no rays of light, and the background is not covered | One exact sum for each pixel, with no more passes; the grid of cells is in the advanced level | Low | 0.3 |
| E47 | Every picture asks the graphics card for its textures again, and the glow adds up to 11 small passes; not measured on a phone | The driver reuses the memory, and there is no phone to measure | Medium | 0.3 |
| E48 | Smoothed edges still shake a little when the camera moves, and things thinner than a pixel break up | It looks at one finished picture; joining several needs how each thing moved | Medium | 0.3 |
| E49 | Particles follow their entity instead of staying behind, go through things, are round without an image, receive no light and cast no shadow; they are drawn over every see-through model | Their place is computed from the tick alone, which needs no memory and makes each picture the same | Medium | 0.3 |
| E60 | Contact shade only knows what the picture shows: nothing at its edges or behind other things, and the light of lamps ignores it | It looks at the depth of the picture, at half its size | Low | 0.3 |
| E61 | A room is seen from its middle: what is hidden from there sends no light, light goes through what is inside, and small things receive it softly. In reflections, a thing far from the walls looks stretched and out of place, a mirror shows itself, and particles and the reflections of other things are missing. A lamp that shakes or a character that moves draws the room six times in each picture; not measured on a graphics card | A picture from one point is what fits the universal level; the picture itself is searched in step 3 | Medium | 0.3 |
| E51 | The rules cannot ask a model anything: when an animation ends, or where its hand is to put a sword in it | Rules never read a model, so that a game plays the same without it | Medium | 0.3 |
| E52 | The pose of every entity is computed again for each picture, also of those that the camera does not see: 6 to 11 microseconds for 60 bones in one core of a server, so 1,000 characters take about 10 ms | It is on the drawing thread, so it does not delay the rules | Medium | 0.3 |
| E39 | Sprites have no half transparent pixels, and in pixel art the edges of a 3D model or a shape that moves change from one picture to the next | Only flat images are moved to a whole pixel | Low | When a game needs it |
| E40 | A palette of 256 colours compares each pixel with all of them: 58 thousand pixels at 320 x 180, a million at the largest size | It is one short pass; not measured on a phone | Low | 0.3 |
| E43 | The volumes of music and effects are chosen when the game starts, not during it | There is no menu yet to change them in | Low | 0.3 |
| E44 | A loop that plays faster than it was recorded may add faint high tones that are not in the file | Kira reads between samples with four of them and no filter; layers near the values of the game avoid it | Low | 0.3 |
| E45 | Loops were only heard as numbers in tests: no recording of a real engine was tried | None in the repository | Medium | When a game needs it |
| E46 | Between two layers of a loop the volume can drop or rise by several decibels, depending on when each started | Both have the same height there, so their waves add or cancel; the recordings are not kept in step | Medium | 0.3 |
| E50 | An Android package copies its files each time it starts, keeps them twice, and is signed for tests, not in the format of the Play store | The engine reads files, not packages, and nothing is published yet | Medium | 0.3 |
| E62 | On Windows without a graphics card, a program that opens several renderers at the same time may end with an access violation while they open. It was seen twice, both in the tests called `picture` | The cause is not known; a game opens only one renderer | Medium | 0.3 |
| E70 | Above 20 metres per second, what is pushed without friction against the wall of a map that changes thickness in every row falls up to a tenth slower | Rapier sweeps against each box of a map on its own | Low | When a game needs it |
| E71 | Rules can add entities with a map, and more things inside maps, beyond the limits that `check` gives a scene | Counting them in every tick costs time | Low | 0.3 |
| E72 | In a window that only offers sRGB formats, touch buttons and sticks are drawn much lighter | The graphics card mixes them with other numbers there; no system tried offers only those | Low | 0.3 |
