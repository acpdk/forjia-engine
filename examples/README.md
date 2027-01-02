# Examples

What the engine does not do by itself, because each game wants it another way. Each folder has a scene and
its files: copy them to a game and change them. Nothing in the engine uses them, and tests check that they
work.

    cargo run -p starter -- capture examples/drawn/scene.json --inputs games/starter/inputs/idle.json \
        --tick 1 --width 1280 --height 720 --out drawn.png

| Folder | What it shows |
|---|---|
| [cloth](cloth) | Fabrics for an entity with `cloth` (`cloth.wgsl`): `satin`, `velvet` and `thin` go from 0 to 1, and their threads are seen from near |
| [crowd](crowd) | A field for 500 players, who push boxes. Its `SIGHT` of 40 metres makes each computer have only what is near its player: [Hundreds of players](../docs/network.md#hundreds-of-players) |
| [cut_out](cut_out) | Drawings with thickness, as cut out of a board, with shadows and fog between them, and the blur of a lens on what is far from what matters (`lens.wgsl`): `sharp` is the distance of what is seen best, so the rules follow the hero with it. The blur costs more than the thickness, so leave it out where nothing is far |
| [drawn](drawn) | A drawing: light in two steps and shadows that end in a line (`drawn.wgsl`), and a dark line around what is in front (`ink.wgsl`). With `edge`, a character has a bright edge |
| [hair](hair) | Hairstyles made with a formula (`src/styles.rs`): `parted` in the middle and a `ponytail` with its band. The rules give them to the hair at the beginning. `cargo run -p hair -- capture examples/hair/scene.json …` draws them |
| [smoke](smoke) | Smoke that takes the shape of the rooms: rules that move it in the cells of a grid (`src/cloud.rs`), and a material that `fills` a box and draws it with its light and shadows (`smoke.wgsl`). `lumps.png` is its noise. `cargo run -p smoke -- capture examples/smoke/scene.json …` draws it |
| [together](together) | A game for four players, each on their computer: they push balls off a table. Its `Cargo.toml` asks for `online`, and [Playing over a network](../docs/network.md) says how to serve it |
| [untiled](untiled) | A large ground with a small image that is not seen to repeat (`untiled.wgsl`): pieces of it, moved and turned by chance. `repeats` is how many times the image fits along the side, `pieces` how many pieces fit along the image, fewer to keep large features whole, `turn` how far they turn, in degrees (0 for a wall or rock with layers), and `edge` how narrow the mix between them is. It suits earth, grass, rock and plaster. Long cracks and boards are cut. For tiles that are all as large, `steps` says how many steps of whole tiles fit along the image, and `turn` is 0: `[2, 2]` for a chequered one of 4 by 4. Bricks laid by hand still show some mix |
| [water](water) | Water in a box (`water.wgsl`): waves that move its top, what is seen through it, lines of light on the ground, foam where it meets something, and what it reflects. `waves` is their height in metres, `clarity` how many metres are seen through it, and `flow` where it goes. It only looks right from above, and what moves in it leaves no ripples: rules can give it those with `reads_grid` |
