# Platforms and graphics rules

A game must look the same on every computer and phone, whoever made its processor or graphics card.
These rules decide what `forja-render` may use. Every change to it follows them.

## What "the same" means

- **The same**: geometry, lights, shadows, materials, effects and colours. The rules of the game also
  give the same result.
- **Different**: only the resolution in pixels and the pictures per second. A slow device lowers those
  two. It never turns an effect off.
- **Not promised**: equal pixels. Graphics cards round differently, so pictures of two devices are
  compared with a small tolerance, never bit by bit.

## Rules

1. **One set of techniques.** It fits in the default limits of WebGPU and asks for no optional feature.
   There are no quality levels that change how a game looks.
2. **Nothing of one maker.** No DLSS, no CUDA, and no shader or extension of one brand. Something that
   only lowers the delay, such as NVIDIA Reflex, may be added as an option if the picture does not
   change and the game works the same without it.
3. **Shaders are WGSL.** wgpu translates them for each system. No shader is written twice.
4. **The engine decides the colours.** Light is computed in linear RGB and the result is sRGB with 8
   bits. The format that a window offers must not change them.
5. **One texture file for every platform.** If textures are compressed in the graphics card, the game
   converts them when it loads them: BC on desktop, ASTC or ETC2 on phones.
6. **The simulation never depends on the processor.** No SIMD that changes a result and no sine or
   cosine of the system: `libm` computes them.
7. **What belongs to one system stays in its crate.** Graphics in `forja-render`, sound mixing in
   `forja-audio`, window, input and speakers in `forja-platform`. Rules and scenes never ask which
   system they run on.

## Platforms

| Platform | Graphics | Checked by CI |
|---|---|---|
| Linux x86-64 | Vulkan | Every test, with Mesa's software driver |
| Linux ARM64 | Vulkan | Every test except the window, with Mesa's software driver |
| Windows x86-64 | DirectX 12 or Vulkan | Every test except the window |
| macOS ARM64 | Metal | Every test except the window |
| Windows ARM64, macOS x86-64 | DirectX 12 or Vulkan; Metal | It compiles, without the window, input and commands |
| Android ARM64 | Vulkan 1.1 or later | It compiles, without the window, input and commands |
| iOS ARM64 | Metal | It compiles, without the window, input and commands |
| Consoles | One for each console | Nothing: they need a licence |

Phones still need touch controls, pausing when the system hides the game, and a package to install
([debt](debt.md) E31).

## Consoles

Each maker gives its tools only to licensed developers, so no code for them can be in this repository.
SDL has versions for Nintendo Switch, PlayStation and Xbox under the same condition. wgpu has none, so
each console needs its own graphics code behind the interface of `forja-render`. Rule 7 is what keeps
that possible without changing a game.
