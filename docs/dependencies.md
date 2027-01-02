# Dependencies

Versions are pinned in `Cargo.lock`. `.cargo/config.toml` leaves out releases younger than 7 days.
`deny.toml` lists the licences allowed and each crate with another one.

| Crate | Used for |
|---|---|
| wgpu | Graphics on Vulkan, Metal, DirectX 12 and WebGPU |
| wasm-bindgen, wasm-bindgen-futures, js-sys, web-sys | Only in a browser: its page, its devices, its sound and its connections. wgpu already brings them |
| glam | Vectors and matrices, in scalar mode and with sines from the `libm` crate, so results do not depend on the processor or the system |
| rapier2d, rapier3d | Collisions and movement, with `enhanced-determinism`, and with `parallel` except in a browser |
| serde, serde_json, serde_path_to_error | Read and write JSON, with every number exact to the last bit (`float_roundtrip`); the place of a mistake |
| schemars | JSON Schema of the formats, from the same types |
| rayon | The threads that share the work of a tick and of a picture. Rapier already brings it; not in a browser |
| rand_pcg, rand_core | Random numbers with a published, stable sequence |
| miniz_oxide | Makes smaller the copy of a game for who enters it late; `png` already brings it |
| postcard | Compact bytes of the world for its hash, with the exact bits of each number; the packets of a game played over a network |
| wtransport, tokio | Only in `forja-connect`: WebTransport, which is QUIC as browsers speak it, with the encryption of rustls and ring. They bring about 100 crates, so only a game that is played over a network should have them |
| clap | Command line |
| sdl3, sdl3-sys | Window, keyboard, mouse, gamepads, wheels, joysticks and speakers; SDL 3 is built from source with CMake |
| kira | Mixes the sounds; it also decodes FLAC, through symphonia. Its output to the sound card (cpal) is left out |
| hound | Write sound files |
| assert_no_alloc | Only in tests: stops them when the sound thread asks for memory |
| raw-window-handle | Pass the window to wgpu |
| png | Write pictures, and decode the PNG textures of models |
| gltf | Read the description of a GLB model. Its own reader of files and its image support are not used |
| zune-jpeg | Decode the JPEG textures of models |
| skrifa | Read the letters of a font: the crate of Google Fonts, which Chrome uses |
| half | Numbers of 16 bits for the texture of letters; wgpu already brings it |
| pollster | Wait for wgpu without an async runtime |

Written here: the FNV-1a hash (3 lines), because the standard library's hasher may change between
Rust versions. It finds differences; it is not for security. Also the limiter of the mix,
because Kira only has a compressor, which lets peaks through, the reader of loops that change their height,
the echo of rooms and the side of a sound in headphones, so that they have the same bits on every system. And the cuts of what breaks
(`forja-pieces`), so that they have the same bits on every system.

## Licences of what a game ships

Every crate allows closed games. A game that ships must include the notices of its crates. The
decoder of FLAC (symphonia) and one queue of Kira (triple_buffer) are under MPL-2.0: the game must also
say where their source code is, which is crates.io while they are not changed.
