# Roadmap

## 0.1: the loop

Write a scene, check it, play it, compare it and see it, all without a window. Done.

## 0.2: a game a person can play

- Done: a window and every input device through SDL3, bindings in a text file, analogue inputs in the
  input log, input read right before the tick that uses it.
- Done: force feedback for wheels (push, spring, damper and friction) and rumble for gamepads.
- Done: sound by event, music and position, with 2.7 ms buffers, and `listen` to check it without speakers.
- Done: sounds that last and change with the game, such as an engine, and volumes for music and effects.
- Done: the echo of each room, from its size and its walls, and the side of each sound in headphones.
- Done: several tracks of music at once, whose volume the rules change little by little.
- Done: physics with Rapier in 2D and 3D: boxes, balls, capsules, the tiles of maps, sensors, lifts and rays.
- Done: boxes, balls and capsules that break into pieces, by a hit or by the rules.
- Done: values of the game in each entity, such as the health.
- Done: menus described in the scene.
- Done: levels that lead to others.
- Done: huge maps, of which only the regions near the player are in the game.
- Done: saved games, from any tick, as text.
- Done: the delay from input to picture, measured and reported.
- Done: a ground of heights, things in many places, water, smoke that fills rooms, a lens that focuses and eyes that get used to the colour of the light.
- Done: three quality modes, which find the rate and the pixels by themselves.
- Done: what a person played, saved as an input log, orders to pause a play, go on tick by tick and close it, and what a click on
  a paused one points at.
- Done: 3D models with their textures, from GLB files.
- Done: pixel art: a small picture enlarged without blur, sprites, animations by frames, tile maps, relief,
  also worked out from the drawing, and palettes.
- Done: tiles that rules change during the game and platforms crossed from below.
- Done: ground of tiles that the rules dig and fill at any point, which collides, is seen and stops the light, and whose loose
  pieces fall.
- Done: shadows of sprites and tiles in a flat level, with sharp or soft edges, and light that bounces in it.
- Done: drawings with thickness, for levels with depth.
- Done: drawn characters that move and bend with bones.
- Done: a sun chosen by the scene, with shadows.
- Done: contact shade, lamps with shadows, a sky that lights and is reflected, reflections and light that bounces in each room, fog, exposure, also one that follows the light, colour, glow, smooth edges, particles, and shapes and models with materials that the game writes.
- Done: text on screen.
- Done: equal results on Linux x86-64 and ARM64, Windows x86-64 and macOS ARM64.
- The same picture on every system, within a small tolerance, by [the graphics rules](platforms.md). Done with
  the software drivers and the simulated phones of CI; real graphics cards are missing (E2).

## Several players over a network

- Done: rules for several players, a server, clients that guess and correct, and rehearsals over an invented bad network.
- Done: a command, `network`, to rehearse a game over a bad network, for an agent.
- Done: encrypted connections with a known server, for programs.
- Done: commands to serve a game and to join it with an input log, for an agent.
- Done: to join it with a window, with a camera for each player.
- Done: to join it from a browser.
- Done: corrections that are not seen as jumps.
- Done: entering a game that has begun, and coming back after long away.
- Done: hundreds of players in one server, where each only has what is near.
- Done: several servers for one world, each with its zone, which hand over who goes from one to another.
- Done: zones that change with how many players each one has.
- Done: the others go on with all that a server had when it stops.
- A server that comes back to the game after it stopped.

## 0.3: an engine of ForjIA

- Done: ForjIA makes games with it, from `games/starter`, the project that it copies. They open without a
  command line.
- Done: what a game promises, checked in every tick of a play.
- Done: `run --physics`, which finds what goes wrong in the physics, `judge`, which finds the things with the
  wrong light, and `rehearse`, which finds where the fine shadows go.
- Done: a bot that plays step by step without a window, for ForjIA.
- Done: animated models, with bones or by parts, that change from one animation to another little by little,
  and faces with expressions.
- Models that break into pieces.
- Done: characters that climb steps and slopes.
- Done: cloth and hair that move with the wind and with who wears them.
- More physics: joints, layers that ignore each other, and collisions with the shape of a model. The ones with
  the shape of the ground are done.
- Done: packages for Android and iOS, played in simulated phones.
- The advanced graphics level of [platforms](platforms.md). Built, off and not measured: light that bounces around the camera in any scene.
- Done: games in a browser with WebGPU.
