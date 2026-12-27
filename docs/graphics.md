# Graphics: what the engine will use, and why

This is a plan. Only what [the roadmap](roadmap.md) marks as done exists today. It says which
techniques `forja-render` will use, so that an agent does not choose again for each change. A
technique that is not here needs a reason and a change to this file first.

## How a technique is chosen

A technique enters only if it meets every point:

1. **Nothing is baked.** An agent changes a level and sees the result at once.
2. **Nothing is tuned by hand.** It works with levels made by an agent, whatever they contain.
3. **Its cost barely depends on the content.** Between two techniques, the one with a higher fixed
   cost and a lower cost for each object wins.
4. **It runs on Vulkan, DirectX 12 and Metal through wgpu**, on hardware of every maker.
5. **A shipped game or engine uses it**, or it is a small part that is easy to replace.
6. **`capture` can check it.** Noise comes from the tick and a fixed seed. An effect that mixes
   several pictures draws a fixed number of them before the capture.

HypeHype is the closest engine to this one: its games are made by people without technical training,
it stores no baked light, and it looks the same from cheap phones to computers. Points 1 to 3 follow
its reasons [1][2].

## Two levels

A game chooses one level. The device never does.

| Level | Runs on | wgpu |
|---|---|---|
| Universal | Phones and desktop | Default limits, no optional feature |
| Advanced | Desktop with a capable graphics card; phones are not promised | Optional features that exist on Vulkan, DirectX 12 and Metal |

Pixel art is a style of the universal level, not a third level.

## Step 1: pixel art

| Technique | Why |
|---|---|
| Draw into a small picture of fixed size, then enlarge it by a whole number with the nearest pixel, with bars around it | Any other enlargement gives pixels of different sizes |
| Keep positions exact in the rules, and round the camera and the sprites to the small grid only when drawing | Without it, sprites shake when the camera moves |
| Sprites, tile maps and animations by frames, from PNG sheets described in text | An agent writes and checks them |
| Optional relief (normal map) for each sprite, lit by the lights of the scene | Dead Cells lights its scenery like this [3] |
| 3D models drawn into the same small picture | Dead Cells turns its 3D characters into sprites before the game ships [3]; here the engine does it while playing. A model is easier for an agent to animate than hundreds of drawings |
| Colours limited to a palette, as the last step | One small table changes the whole look |

No smoothing of edges, mipmaps or temporal effects in this style.

## Step 2: modern 3D, universal level

| Part | Technique | Why |
|---|---|---|
| Surfaces | Metal and roughness | The models already use it, and they look right under any light |
| Order of drawing | Deferred, with 64 bits per pixel besides depth, and as few passes as possible | Light costs the same whatever the scene has. HypeHype just reaches 60 pictures per second on a 99-dollar phone [1] |
| Sun shadows | Shadow maps in cascades, in one atlas, drawn in one pass | [1] |
| Other lights | Lists of lights for each tile of 32 x 32 pixels, made in the processor; shadows in a shared atlas | The plan of HypeHype before its random choice of lights, which is in step 3; it needs no compute shader, slow on common phones [1] |
| Contact shade | GTAO at half resolution | Replaces part of the light that is not baked [1] |
| Reflections | Surroundings drawn when the level loads, in octahedral maps | One pass instead of six [1] |
| Animation | Bones, computed in the vertex shader | Works everywhere |
| Final image | Bloom by mipmaps, exposure, one tone curve and colour, joined in one pass | Fewer trips to memory [1] |
| Edges and size | Temporal smoothing and enlargement, starting from Arm ASR | MIT licence, made from FSR 2 for phones [4]. It has to be translated to WGSL |

## Step 3: advanced level

In this order, each part measured on real graphics cards before the next one starts.

| Part | Technique | Why |
|---|---|---|
| Geometry | Models cut into small groups of triangles, chosen and discarded by the graphics card, drawn into a visibility buffer | DOOM: The Dark Ages uses a visibility buffer with deferred light [5]. Detail that changes by group, as in Nanite, comes after it |
| Indirect light | The caches of idTech 8: light of the world in a hash table, volumes around the camera, and one ray per pixel at reduced resolution that computes no light | About 2 ms on consoles at 60 pictures per second or more, and nothing baked [6] |
| Rays for that light | First through the depth of the picture, then through a distance field made by compute shaders | **Not proven together**: idTech 8 uses the ray hardware. AMD Brixelizer GI shows that distance fields can feed such caches [7] |
| Many lights with shadows | A few lights chosen at random for each tile, then cleaned over time | Fixed cost with any number of lights. HypeHype runs it on cheap phones, so it can move to the universal level [2] |
| Reflections | The picture itself, then the surroundings, corrected with the indirect light | What DOOM: The Dark Ages falls back to when it traces no rays [6] |
| Fog and smoke | A grid of cells in front of the camera, lit by the same volumes | The same grid lights glass and particles [6] |

If a phone needs indirect light, the candidate is voxels in bricks: about 2 ms and 30 MB on the best
phones of 2023 [8]. That is too much for cheap ones, and the level must look the same on all, so it
stays out for now.

## Left out

| Technique | Why |
|---|---|
| Baked light | id Software estimated up to 110 GB and 68 days for its last game [6] |
| Ray hardware | wgpu 31.0.1 offers ray queries only on Vulkan, as an experiment [9]. Look again with each version of wgpu |
| Mesh shaders | wgpu translates them from WGSL only for Vulkan [9]; compute shaders do the same work |
| DLSS, FSR 4 and other enlargers of one maker | The game would look different on each card |
| Path tracing, ReSTIR for each pixel | Too slow without ray hardware, and heavy on memory [2] |
| Light with surfels | They know nothing of what the camera has not seen yet [8] |
| MSAA | It multiplies the memory of deferred drawing |
| Hair by strands, tessellation | Much work for few games. Look again when a game needs them |

## Sources

1. Sebastian Aaltonen, [Transitioning HypeHype to Physically Based Rendering](https://community.arm.com/cfs-file/__key/communityserver-blogs-components-weblogfiles/00-00-00-20-66/siggraph_5F00_mmg_5F00_2024_5F00_HypeHype.pdf), SIGGRAPH 2024.
2. Jarkko Lempiäinen, [Stochastic Tile-Based Lighting in HypeHype](https://advances.realtimerendering.com/s2025/content/s2025_stb_lighting_v1.1_notes.pdf), SIGGRAPH 2025. Its cleaning over time was still unfinished.
3. 80 Level, [interview with the developers of Dead Cells](https://80.lv/articles/interview-with-the-developers-of-dead-cells) and [its character art](https://80.lv/articles/case-study-dead-cells-character-art-pipeline/).
4. Arm, [Accuracy Super Resolution](https://github.com/arm/accuracy-super-resolution).
5. id Software, [the rendering of DOOM: The Dark Ages](https://gdcvault.com/play/1035744/Rip-Tear-Breaking-Down-the), GDC. Only its summary was read.
6. Tiago Sousa, [idTech 8 Global Illumination](https://www.advances.realtimerendering.com/s2025/content/SOUSA_SIGGRAPH_2025_Final.pdf), SIGGRAPH 2025.
7. AMD, [FidelityFX Brixelizer GI](https://gpuopen.com/fidelityfx-brixelizer/).
8. Shun Cao, [SmartGI](https://community.arm.com/cfs-file/__key/communityserver-blogs-components-weblogfiles/00-00-00-20-66/siggraph_5F00_mmg_5F00_2024_5F00_SmartGI0722.pdf), SIGGRAPH 2024.
9. [wgpu-types 31.0.1](https://docs.rs/crate/wgpu-types/31.0.1), `Features`.
