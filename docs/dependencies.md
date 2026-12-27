# Dependencies

Versions are pinned in `Cargo.lock`. `.cargo/config.toml` leaves out releases younger than 7 days.

| Crate | Used for |
|---|---|
| wgpu | Graphics on Vulkan, Metal and DirectX 12 |
| glam | Vectors and matrices, in scalar mode and with sines from the `libm` crate, so results do not depend on the processor or the system |
| rapier2d, rapier3d | Collisions and movement, with `enhanced-determinism` and without threads |
| serde, serde_json, serde_path_to_error | Read and write JSON; the place of a mistake |
| schemars | JSON Schema of the formats, from the same types |
| rand_pcg, rand_core | Random numbers with a published, stable sequence |
| postcard | Compact bytes of the world for its hash, with the exact bits of each number |
| clap | Command line |
| sdl3, sdl3-sys | Window, keyboard, mouse, gamepads, wheels and joysticks; SDL 3 is built from source with CMake |
| raw-window-handle | Pass the window to wgpu |
| png | Write pictures |
| pollster | Wait for wgpu without an async runtime |

Written here: the FNV-1a hash (3 lines), because the standard library's hasher may change between
Rust versions. It finds differences; it is not for security.
