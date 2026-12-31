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

Done.

| Technique | Why |
|---|---|
| Draw into a small picture of fixed size, then enlarge it by a whole number with the nearest pixel, with bars around it | Any other enlargement gives pixels of different sizes |
| Keep positions exact in the rules, and round the camera and the sprites to the small grid only when drawing | Without it, sprites shake when the camera moves |
| Sprites, tile maps and animations by frames, from PNG sheets described in text | An agent writes and checks them |
| Optional relief (normal map) for each sprite, lit by the lights of the scene | Dead Cells lights its scenery like this [3] |
| Shadows of drawings and tiles for the lamps of a flat level: the processor turns the opaque pixels into edges and keeps, for each lamp, how far the nearest is in 4,096 directions. The shader only looks up one of them, or a few joined two by two for a soft edge | It adds no passes for the graphics card and gives the same everywhere. Edges are found once for each cell, and those between tiles are taken away |
| Drawn characters of parts that hang from bones and bend at the joints, with poses written in text | A few poses give a movement that is smooth at any speed, where drawing each frame needs dozens of images that look the same; an agent writes the angles and reads where each bone is |
| 3D models drawn into the same small picture | Dead Cells turns its 3D characters into sprites before the game ships [3]; here the engine does it while playing. A model is easier for an agent to animate than hundreds of drawings |
| Colours limited to a palette, as the last step, choosing the one that looks nearest in Oklab | One small table changes the whole look |

No smoothing of edges or temporal effects in this style, and no mipmaps for sprites and tiles. A sheet with
`smooth` is a drawing and not pixel art: each cell is a layer of its own with mipmaps, so that none takes the
colour of its neighbours, and its colours are multiplied by their opacity before they are made smaller. The
textures of 3D models keep theirs: without them, a large texture in a small picture flickers.

## Step 2: modern 3D, universal level

| Part | Technique | Why |
|---|---|---|
| Surfaces | Metal and roughness | The models already use it, and they look right under any light |
| Materials of the game (on shapes and models) | The game gives a WGSL function that fills what a surface is, and the engine lights it | The surface shaders of Unity and the spatial shaders of Godot work like this. An agent writes only the look, and light, shadows and reflections stay right |
| Order of drawing (not done: each thing computes its light as it is drawn, in one pass) | Deferred, with 64 bits per pixel besides depth, and as few passes as possible | Light costs the same whatever the scene has. HypeHype just reaches 60 pictures per second on a 99-dollar phone [1] |
| Detail of models (done) | Each model is cut in parts of about 8,000 triangles when it loads. Each part gets half its triangles, joining corners [22], and the result is cut again along other lines, until little is left. For each picture and each shadow the processor takes the simplest parts that are less than half a pixel wrong, or one pixel in what is solid, as Nanite, and leaves out those outside [23] | Nothing to prepare or adjust, no compute shader, no holes between parts, and it depends only on the picture, not on the ones before. The mistake counts the shape, the texture, the light and the bones, and surfaces that lie one on another keep their order. The texture and the light may be four times as wrong as the shape, because they are seen against the same surface and not against what is behind it. A shadow counts the shape and where it looks, and not the texture, because it does not show it. What is seen from both sides and is made of loose pieces, such as grass and leaves, does not go: the pieces that stay are drawn wider, by no more than the mistake of the step, to cover what all of them did. It is the idea of Nanite [24] with larger parts, so that a phone can do it. Loose pieces with no simpler form, such as twigs, go whole. A piece may go through another one once it is seen as less than a pixel. When a picture needs more than 50 million triangles, every model may be more than half a pixel wrong, as little as is enough. A mesh with shapes keeps its pieces as they are |
| Ground made of heights (done) | One grid of 32 x 32 squares drawn in many places, with squares that double their side as they go away from the camera. The vertex shader reads the heights, and the corners of each level go to those of the next one before it ends [39] | The CDLOD of Strugar. No holes between levels, nothing to prepare, no optional feature of the graphics card, and 2 bytes for each height. The normal comes from the heights in each pixel, so that far relief is still seen |
| Models in many places (done) | What does not change of each copy is made once. The copies are in squares of 32 metres, and the squares at about the same distance are drawn together with the same detail, that of the nearest one. Copies smaller than a pixel are not drawn | The processor looks at squares and not at each tree, so a forest of thousands costs it little |
| Compressed textures (done) | When a model loads, the graphics card itself turns its textures of 512 pixels or more a side into BC7, always in mode 6, and its relief into BC5 [27]. If it does not read these, as in a phone, into ASTC of 4 x 4 pixels and EAC [35]. The third number of the relief comes from the other two | A quarter of the memory with nothing to prepare, and one file for every platform. With 6 real models at half their size, in decibels: colours keep 39 to 46 in BC7 and 39 to 48 in ASTC, materials 31 to 45 and 31 to 46, and relief 37 to 53 in BC5 and 35 to 51 in EAC. Pixel art keeps its exact colours. Models with the same texture keep it once |
| Sun shadows (done) | Four shadow maps of 1024 pixels a side in cascades, in one atlas, drawn in one pass | [1]. Each covers a ball around its part of the view and moves by whole pixels, so that edges do not shake. What is still is kept in a second atlas: when the camera moves only the strip that comes into each map is drawn, and what moves goes over a copy. Where each map ends follows a fixed rule, or `sun.shadow_ends`: `rehearse` counts how far each pixel of some plays is and tries every place of the ends, to leave the shadows as fine as those pixels. It is the idea of sample distribution shadow maps, but found before the game, so that no picture waits for it and no edge shakes. On a slow computer the three that are further take turns |
| Other lights (done) | Lists of up to 128 lights for each tile of 32 x 32 pixels, made in the processor; shadows in a shared atlas | The plan of HypeHype before its random choice of lights, which is in step 3; it needs no compute shader, slow on common phones [1] |
| Contact shade (done) | GTAO at half resolution [21], from models with the detail of that resolution | Replaces part of the light that is not baked [1] |
| Fine sun shadows close to things (done) | In the same pass as the contact shade, each of its pixels walks 8 steps over the depth of the picture towards the sun, for about 5 pixels of the shadow maps at that distance. What it finds a little in front hides the sun. Four pixels together start at four different distances, and each one takes the share of the 3 x 3 around it that found something, where the four count the same | A blade of grass is thinner than a pixel of the shadow maps, so it had no shadow. This one is as fine as half the picture, costs the same with any number of triangles, and has no dots nor teeth, because no pixel shows its own steps alone. Only what the picture shows casts it, and the shadow maps give the rest |
| Sky (done) | Three colours, and the sun, computed for each direction and width of reflection. The share that reaches the eye is the fit of Brian Karis for phones [20] | No textures to prepare, and the rules can change it in each tick |
| Reflections (done) | What is seen from the middle of each room that asks for it, in octahedral maps of 256 pixels a side with five rougher copies, drawn again only when something in it changes, on a slow computer in up to 4 pictures | Nothing to prepare, and one picture alone is already right. What is reflected is moved to the walls of the box of the room, so that it is in its place |
| Reflections of the picture (done) | With `look.mirrors`, a ray goes over the depth of the picture from each shiny surface, in up to 48 steps that get longer, fewer when it is short, and the light that it finds takes the place of the one from the room or the sky. Where nothing stops it, the sky of the picture does, with its fog; where something hides it, what hides it counts in part, so that neither leaves grain. The blur grows with the roughness and the distance | It is right where rooms are not: near things on a floor. One picture alone is already right, because it reads itself and not the last one |
| Indirect light of rooms (done) | What the middle of a room sees is cut in 1,536 patches, and each one lights 8 x 8 x 8 places of the room as its size, distance and slope say. What the middle sees keeps how much light each thing sends back, so that it bounces once more, and reaches the reflections, without drawing the things again | No compute shader, no ray and nothing prepared. Tried first with the light of the middle alone, which coloured walls that are far from the fire |
| Animation (done) | Bones and the shapes of a face, computed in the vertex shader | Works everywhere |
| Final image (done) | Bloom by mipmaps, exposure, one tone curve and colour, joined in one pass | Fewer trips to memory [1]. The glow halves the light up to 6 times with 13 samples and adds it back smoothed [17]. The curve leaves colours as they are up to 0.6 and brings what is brighter towards white as an eye sees it, mixing a curve for each of red, green and blue with one for the three, as Gran Turismo 7 does [36]. Unlike that one it has no conversions with powers, and up to 0.6 it changes nothing. Pixel art and drawings, or `look.colors` as `vivid`, have PBR Neutral, by Khronos [18]: it takes 0.04 from every colour, which made shadows twice as yellow as their stone, and turns strong orange into pink. Each pixel rounds its colour in its own fixed place, so that smooth changes show no bands [17]. Colour is a tint, a saturation and a contrast, three numbers that an agent can write, before the curve so that nothing is cut |
| Exposure that follows the light, as an option (done) | The brightness of 32 x 32 cells of the picture, as powers of 2, goes into 64 steps. The mean without the darkest and the brightest tenth is taken six tenths of the way to a middle grey, little by little with the time of the game | The histogram of Unreal Engine and others, so that neither a lamp nor a dark corner decides. All the way would show a night and a day alike, both grey. Two tiny passes without a compute shader, and the processor never waits for the graphics card to read it. A picture alone is already used to its light, so that `capture` shows what is seen when nothing changes |
| Particles (done) | The place of each one is computed from the tick, a number of its entity and its own number, with the drag of the air in its exact formula and its turns as five waves that never bring them together. The simulation remembers where the entity was, for those that stay behind. Smoke is added on a grid of 16 x 16 squares from the nearest to the light to the farthest, for the sun, the sky and the strongest lamp. An image has each cell in its own layer, with its smaller copies, and each cell melts into the next. Their ragged edge is noise computed in each pixel, their light is computed at their four corners, and they fade out near solid things | Nothing to save: `capture` shows any tick, and it is the same everywhere. The rules never read them. The curls of the smoke are lit as if the noise were its depth, which is far cheaper than a volume |
| Flames (done) | When a level with flames loads, the processor computes 64 pictures of the air over a small fire, of 64 x 128 cells, in about 0.1 s: heat lifts the air, the air keeps its volume [37] and its small turns are given back [38]. Each flame shows them from another moment, each picture is moved as its air goes until it meets the next, and the heat becomes colour and edge in each pixel | Games use sheets of flames made in other programs; here there is no file, nothing to draw and nothing to adjust, and it only adds, multiplies and takes roots, so that it is the same everywhere. Heat stays smooth when it is enlarged, so the edges are sharp from near with small pictures. A flame needs 3 reads of a texture, and a fire 14 flames |
| Large particles (done) | When the large ones cover the picture more than 6 times, they are drawn with a quarter of the pixels, and each pixel joins the four around that are as far as it is | Fire or smoke that fills the picture is the worst case of particles. In it they take half the time with a software driver. It depends on the picture and never on the device, so it looks the same everywhere |
| Water (done) | 32 waves of different lengths, whose crests are sharper than their hollows, computed from the tick; those smaller than a pixel become roughness. A grid of 128 x 128 cells is closer near the camera. Each pixel looks for its reflection in the picture as `look.mirrors` does, bends what is under it, and takes from it the light that so many metres of water lose. The lines of the sun on the bottom come from how much the waves bend there. What moves in it leaves rings, which the simulation remembers for 5 seconds; they are added up on a map of 512 x 512 heights and slopes, only while there are any | The waves of Gerstner, as in GPU Gems [34], give the same water in each tick with nothing to simulate or prepare, and need no compute shader. The spectra of Tessendorf, with thousands of waves, would look less regular from high above the sea |
| Simple fog (done) | Thicker with distance, and thinner upwards, computed exactly for each pixel | It needs no more passes |
| Light in the fog, as an option (done) | A grid of 128 x 72 x 48 cells in front of the camera, with the light and the shadows of each one, added up away from it | The grid of Wronski and Frostbite, which most engines use [26]. Glass and particles read it too. The light from all sides is computed in every second cell away from the camera, because with `look.bounced_light` it took most of the time. How thick the fog is stays exact for each pixel, so the coarse cells only change its colour. It keeps nothing from the picture before |
| Edges (done) | One pass over the finished picture, as FXAA 3.11 of NVIDIA [19] | It is cheap, works with any way of drawing, and one picture alone is already smooth, so that `capture` shows what the player sees |
| Size (done) | The scene drawn smaller, with its edges smoothed, and enlarged along its edges and sharpened, as FSR 1 [25]. Smooth changes and texts come after, with every pixel | One picture alone is already right, so that `capture` shows what the player sees, and it works with any way of drawing. Textures are half as much sharper as FSR 1 advises: with all of it, thin lines broke |
| Edges in movement, and a sharper size, as an option (done) | Each picture is moved by a part of a pixel and joined with the ones before, in the final size, as FSR 2 and Arm ASR [4], in one pass. What moved is drawn once more to know where each pixel was | It gives back most of what a small size loses. `capture` joins 16 pictures of the same moment. It is written for this engine: Arm ASR has many more passes, to keep more thin detail in movement |
| Text and icons, over the picture and on things (done) | Distance fields | Valve's method: one small texture stays sharp at any size [11]. Each letter is 128 pixels a side and is made when it is first seen, from the exact outline. Icons are the letters of a font of icons |
| Cloth (done) | The rules keep a sheet of up to 600 squares, with threads that pull with extended position based dynamics in many small steps [29]. The picture puts smooth curves through its points. A weave that fades out from far, light that goes through it, and the sheen of velvet [30] | It is deterministic, `capture` shows any tick, and the rules can ask how it is. Small steps need no number to adjust: a cloth stretches the same with any length of a tick |
| Hair and fur by strands (done) | The rules move 128 locks of 12 points in the same way. The graphics card grows up to 100,000 hairs that follow the three nearest locks, as ribbons that look at the camera, with the light of Marschner in the short formulas of Karis [31][32]. Hair shades itself by how deep it is behind the first hair that the sun finds [33]. From far there are fewer and wider hairs | An agent describes it with a length and a colour, and there is no texture of hair to paint or to place. The cost follows the pixels that it covers. It needs no compute shader or optional feature. Hair by strands was left out before, for few games need it; an engine that aims at realistic people does |
| Drawn look, as an option (done) | Light falls in two steps, a bright edge on the figures, and dark lines where the depth of the picture jumps | Team Fortress 2 passes light through a table and lights the edges, so that a player tells each figure at a glance [12]. Two fixed steps need no table to prepare. The lines cost the same whatever the scene has. It needs less detailed models than realism |

## Step 3: advanced level

In this order, each part measured on real graphics cards before the next one starts. A part built before
that is off unless the scene asks for it.

| Part | Technique | Why |
|---|---|---|
| Geometry: choice (done as an option that is off, not measured) | The parts of step 2 cut in clusters of 128 triangles, which a compute shader chooses by detail, by what is in sight and by what something hides. First it draws what the last depth does not hide, and then what the new depth shows that was missing [24] | The picture is the same, whatever the picture before had. The contact shade already has the depth of the same picture, so that even one picture alone skips what is hidden. It needs no optional feature. In a scene of walls with 144 statues it draws 36 thousand triangles instead of 2.1 million; in an open courtyard, 283 instead of 301 thousand. Materials of the game use it too: their numbers and images go in the bindings of the draw, and the box of each cluster grows by as much as they may move a corner |
| Geometry: visibility buffer | Those clusters drawn into a visibility buffer | DOOM: The Dark Ages uses one with deferred light [5]. It is only worth it if a real card shows that the triangles are what takes the time |
| Indirect light | The caches of idTech 8: light of the world in a hash table, volumes around the camera, and one ray per pixel at reduced resolution that computes no light | About 2 ms on consoles at 60 pictures per second or more, and nothing baked [6] |
| Indirect light around the camera, as an option (first part done, not measured) | Five boxes around the camera, each twice as large as the one before, of 64 x 32 x 64 cells that know how far the nearest thing is. A cell with a surface keeps the light that it sends to each of its two sides. In each box, 16 x 8 x 16 probes send 128 rays through the cells, which only read that light; those with no surface near, which only light what is in the air, send 32. Light bounces twice, and each pixel joins the 8 probes around it, leaving out those that do not see it [28]; it looks for them once, for the light that it receives and for what it reflects | One picture alone is already right. While a game goes on, what did not change is kept, and what did is computed, from the largest box to the smallest, in small steps of about the same work, in as much time at any rate of pictures; the light goes evenly to the new one and ends as in a picture alone. The light of a box depends only on what it has and on the larger ones, so the camera that goes a few metres, or a small thing that moves, changes only the smaller boxes. The boxes take the place of the hash table and of the volumes of idTech 8, with a cost that does not depend on the scene. It needs only the default limits of wgpu, with compute shaders. Still missing: the ray of each pixel, which would show what is smaller than the distance between two probes |
| Rays for that light | As Lumen without ray hardware: first through the depth of the picture, then a short way through the distance field of each model, then through one distance field of the whole scene | Unreal ships it, and it needs no special hardware [13]; AMD does something similar [7]. The fields are made when a model loads, in about the time that its file takes to be read; their cells are of 25 cm, or larger when a model would have more of them than a cube of 98 cells a side. The field of the scene exists, in the boxes of the row above; a box is merged again when something in it moves. The depth of the picture and the field of each model are not used by rays yet. **To prove**: idTech 8 feeds its caches with ray hardware, and nobody has shown them with these fields |
| Many lights with shadows (done as an option of the universal level, not measured yet) | The processor lists up to 64 lamps for each of 16 x 9 x 24 cells in front of the camera. Each pixel computes the light of 16 of them, and looks at the shadow of 4, chosen at random by how much they light it. Joining pictures cleans it over time. 128 lamps share one atlas, with maps of 256, 128 or 64 pixels a side, and each picture looks at those of about 16 | Fixed cost with any number of lights, as in HypeHype [2]. It chooses for each tile and needs the depth first; here each pixel chooses, so that its neighbours tell `steady` which colours are likely, and cells also serve fog and see-through things |
| Reflections | The surroundings corrected with the indirect light, where neither the picture (done, in step 2) nor a room knows them | What DOOM: The Dark Ages falls back to when it traces no rays [6] |
| Smoke that fills rooms, as an option (done, not measured on a graphics card) | The rules keep cells of half a metre that push what they have too much of to those beside, unless a ray of the physics finds a wall between them. The picture has twice as many places along each axis, made with the walls in mind so that no smoke is seen behind one. A ray for each pixel adds what it crosses, with noise at the edges, and the light is computed in the cells | In Counter-Strike 2 every player sees the same smoke, and it reacts to shots [14]. How Valve does it is not published, so this design is of this engine. In the rules it is deterministic, and an agent can ask whether it hides something. Holes are lines with a radius and not part of the cells, so that the one of a bullet is sharp. It needs no optional feature, so it is in the universal level |
| Fine sun shadows far from things | Virtual shadow maps, as Unreal: only the pieces that the picture needs, kept while nothing moves | Only if the cascades and the fine shadows close to things are not enough. Each light adds its own cost [15], so other lights keep the shared atlas |

Rooms already have indirect light in step 2. This one is for what they cannot do: large open places,
and light that something hides from the middle of the room but not from the rest. Its first part was
built before the measures that this step asks for, so it is off unless `look.bounced_light` asks for it,
and those measures decide whether it stays, and with how many cells, probes and rays.

## Left out

| Technique | Why |
|---|---|
| Baked light | id Software estimated up to 110 GB and 68 days for its last game [6] |
| Ray hardware | wgpu 31.0.1 offers ray queries only on Vulkan, as an experiment [9]. Look again with each version of wgpu |
| Mesh shaders | wgpu translates them from WGSL only for Vulkan [9]; compute shaders do the same work |
| DLSS, FSR 4 and other enlargers of one maker | The game would look different on each card |
| Path tracing, ReSTIR for each pixel | Too slow without ray hardware, and heavy on memory [2] |
| Light through voxels, as SVOGI of CryEngine | 3 to 4 ms on Xbox One without ray hardware [16], but Epic tried it for Lumen and light leaked through walls [13]. It is the second option if the distance fields fail |
| STP of Unity | It does the same work as Arm ASR, whose licence is known to be free |
| Light with surfels | They know nothing of what the camera has not seen yet [8] |
| More roughness where the surface or its relief curves within a pixel, against shine that sparkles [10] | Tried in the reference scene with the camera moving: it took away 2 % of the flicker, and curved metal shone far more than in a picture 16 times larger |
| MSAA | It multiplies the memory of deferred drawing |
| Tessellation | Much work for few games. Look again when a game needs them |

## Sources

1. Sebastian Aaltonen, [Transitioning HypeHype to Physically Based Rendering](https://community.arm.com/cfs-file/__key/communityserver-blogs-components-weblogfiles/00-00-00-20-66/siggraph_5F00_mmg_5F00_2024_5F00_HypeHype.pdf), SIGGRAPH 2024.
2. Jarkko Lempiäinen, [Stochastic Tile-Based Lighting in HypeHype](https://advances.realtimerendering.com/s2025/content/s2025_stb_lighting_v1.1_notes.pdf), SIGGRAPH 2025. Its cleaning over time was still unfinished.
3. 80 Level, [interview with the developers of Dead Cells](https://80.lv/articles/interview-with-the-developers-of-dead-cells) and [its character art](https://80.lv/articles/case-study-dead-cells-character-art-pipeline/).
4. Arm, [Accuracy Super Resolution](https://github.com/arm/accuracy-super-resolution).
5. id Software, [the rendering of DOOM: The Dark Ages](https://gdcvault.com/play/1035744/Rip-Tear-Breaking-Down-the), GDC. Only its summary was read.
6. Tiago Sousa, [idTech 8 Global Illumination](https://www.advances.realtimerendering.com/s2025/content/SOUSA_SIGGRAPH_2025_Final.pdf), SIGGRAPH 2025.
7. AMD, [FidelityFX Brixelizer GI](https://gpuopen.com/fidelityfx-brixelizer/): another example of indirect light from distance fields, with code under the MIT licence.
8. Shun Cao, [SmartGI](https://community.arm.com/cfs-file/__key/communityserver-blogs-components-weblogfiles/00-00-00-20-66/siggraph_5F00_mmg_5F00_2024_5F00_SmartGI0722.pdf), SIGGRAPH 2024.
9. [wgpu-types 31.0.1](https://docs.rs/crate/wgpu-types/31.0.1), `Features`.
10. Alex Vlachos, [Advanced VR Rendering](http://media.steampowered.com/apps/valve/2015/Alex_Vlachos_Advanced_VR_Rendering_GDC2015.pdf), GDC 2015.
11. Chris Green, [Improved Alpha-Tested Magnification](https://cdn.fastly.steamstatic.com/apps/valve/2007/SIGGRAPH2007_AlphaTestedMagnification.pdf), SIGGRAPH 2007.
12. Jason Mitchell and others, [Illustrative Rendering in Team Fortress 2](https://cdn.fastly.steamstatic.com/apps/valve/2007/NPAR07_IllustrativeRenderingInTeamFortress2.pdf), NPAR 2007.
13. Daniel Wright and others, [Lumen](https://advances.realtimerendering.com/s2022/SIGGRAPH2022-Advances-Lumen-Wright%20et%20al.pdf), SIGGRAPH 2022.
14. [What Valve said about the smoke of Counter-Strike 2](https://esports.gg/news/cs-go/counter-strike-2-innovates-in-the-way-smokes-are-used-in-game), as reported by esports.gg.
15. Krzysztof Narkowicz and Tiago Costa, [MegaLights](https://advances.realtimerendering.com/s2025/content/MegaLights_Stochastic_Direct_Lighting_2025.pdf), SIGGRAPH 2025.
16. Crytek, [Voxel-Based Global Illumination](https://cryengine.com/docs/static/engines/cryengine-5/categories/23756816/pages/25535599).
17. Jorge Jimenez, [Next Generation Post Processing in Call of Duty: Advanced Warfare](https://www.iryoku.com/next-generation-post-processing-in-call-of-duty-advanced-warfare/), SIGGRAPH 2014.
18. Khronos, [PBR Neutral tone mapper](https://github.com/KhronosGroup/ToneMapping/tree/main/PBR_Neutral).
19. Timothy Lottes, [FXAA](https://developer.download.nvidia.com/assets/gamedev/files/sdk/11/FXAA_WhitePaper.pdf), NVIDIA, 2009.
20. Brian Karis, [Physically Based Shading on Mobile](https://www.unrealengine.com/en-US/blog/physically-based-shading-on-mobile), Epic Games, 2014.
21. Jorge Jimenez and others, [Practical Realtime Strategies for Accurate Indirect Occlusion](https://www.activision.com/cdn/research/Practical_Real_Time_Strategies_for_Accurate_Indirect_Occlusion_NEW%20VERSION_COLOR.pdf), 2016.
22. Michael Garland and Paul Heckbert, [Surface Simplification Using Quadric Error Metrics](https://www.cs.cmu.edu/~garland/Papers/quadrics.pdf), SIGGRAPH 1997. How seams and layers are kept is of this engine.
23. Paolo Cignoni and others, [Batched Multi Triangulation](https://vcg.isti.cnr.it/Publications/2005/CGGMPS05/), IEEE Visualization 2005.
24. Brian Karis and others, [Nanite, a Deep Dive](https://advances.realtimerendering.com/s2021/Karis_Nanite_SIGGRAPH_Advances_2021_final.pdf), SIGGRAPH 2021.
25. AMD, [FidelityFX Super Resolution 1](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-spatial/), 2021. Its code is under the MIT licence.
26. Electronic Arts, [Physically based and unified volumetric rendering in Frostbite](https://www.ea.com/frostbite/news/physically-based-unified-volumetric-rendering-in-frostbite), 2015. It builds on the volumetric fog of Bart Wronski, 2014.
27. Microsoft, [BC7 format mode reference](https://learn.microsoft.com/en-us/windows/win32/direct3d11/bc7-format-mode-reference). The decoder that a graphics card follows.
28. Zander Majercik and others, [Dynamic Diffuse Global Illumination with Ray-Traced Irradiance Fields](https://jcgt.org/published/0008/02/01/), JCGT 2019.
29. Miles Macklin and others, [Small Steps in Physics Simulation](https://mmacklin.com/smallsteps.pdf), SCA 2019. The threads and what holds them are of this engine.
30. Alejandro Conty Estevez and Christopher Kulla, [Production Friendly Microfacet Sheen BRDF](https://blog.selfshadow.com/publications/s2017-shading-course/imageworks/s2017_pbs_imageworks_sheen.pdf), SIGGRAPH 2017.
31. Stephen Marschner and others, [Light Scattering from Human Hair Fibers](https://www.graphics.stanford.edu/papers/hair/hair-sg03final.pdf), SIGGRAPH 2003.
32. Brian Karis, [Physically Based Hair Shading in Unreal](https://blog.selfshadow.com/publications/s2016-shading-course/karis/s2016_pbs_epic_hair.pptx), SIGGRAPH 2016.
33. Colin Barré-Brisebois and Marc Bouchard, [Approximating Translucency for a Fast, Cheap and Convincing Subsurface Scattering Look](https://www.gdcvault.com/play/1014538/Approximating-Translucency-for-a-Fast), GDC 2011. Here the depth comes from the shadow map.
34. Mark Finch, [Effective Water Simulation from Physical Models](https://developer.nvidia.com/gpugems/gpugems/part-i-natural-effects/chapter-1-effective-water-simulation-physical-models), GPU Gems, 2004. How the light is lost, the lines on the bottom and the foam are of this engine.
35. Khronos, [Data Format Specification](https://registry.khronos.org/DataFormat/specs/1.3/dataformat.1.3.html), its chapters on ASTC and ETC2. The decoders that a phone follows.
36. Kentaro Suzuki and others, [Driving Toward Reality: Physically Based Tone Mapping and Perceptual Fidelity in Gran Turismo 7](https://blog.selfshadow.com/publications/s2025-shading-course/), SIGGRAPH 2025. Only the idea of the mix: the formulas are of this engine.
37. Jos Stam, [Stable Fluids](https://doi.org/10.1145/311535.311548), SIGGRAPH 1999. The fire below, how it cools and how the pictures are joined are of this engine.
38. Ronald Fedkiw and others, [Visual Simulation of Smoke](https://doi.org/10.1145/383259.383260), SIGGRAPH 2001.
39. Filip Strugar, [Continuous Distance-Dependent Level of Detail for Rendering Heightmaps](https://github.com/fstrugar/CDLOD), Journal of Graphics Tools, 2009.
