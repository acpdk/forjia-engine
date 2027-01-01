# Platforms and graphics rules

A game must look the same on every platform it is made for, whoever made the processor or the graphics
card. These rules decide what `forja-render` may use. Every change to it follows them.

## What "the same" means

- **The same**: geometry, lights, shadows, materials, effects and colours. The rules of the game also
  give the same result.
- **Different**: the resolution in pixels, the pictures per second, and how much of the level fits at
  the sides, which depends on the shape of the screen unless the scene fixes it with `screen`. A slow
  device never turns an effect off. `play` shares out some light and shadows between pictures, and lowers
  the resolution by itself down to half the width and height, or the pictures per second, as the quality
  mode of the player says, but not in a browser ([debt](debt.md) E34).
- **Not promised**: equal pixels. Graphics cards round differently, so a comparison between two devices
  needs a small tolerance. `scripts/check_pictures.py` makes it with six scenes, from pixel art to
  realistic, between Linux, Windows, macOS, an emulated Android, a simulated iPhone and Chrome,
  with the drivers of CI (E2).
- **Not promised**: which of two surfaces is seen when they are almost in the same place, such as a
  label 0.02 millimetres over its bottle. Each graphics card chooses other pixels (E160).

## Two graphics levels

The game chooses its level, never the device. A device that does not reach the level gets a clear error,
not a poorer picture.

| Level | May use | For |
|---|---|---|
| Universal | The default limits of WebGPU, with 15 values between shaders instead of 16, and no optional feature, except compressed textures (rule 5) | Computers and phones |
| Advanced | Also optional features of wgpu that exist in Vulkan, DirectX 12 and Metal | Computers with a capable graphics card. Phones are not promised |

Only the universal level exists. The advanced one has no code, and a scene has no field to choose it.

## Rules

1. **One set of techniques for each level.** A game looks the same on every platform of its level. There
   are no quality settings that change how it looks. The three quality modes of `play` only say what a
   device that is not fast enough gives up first: pictures per second or pixels.
2. **Nothing of one maker**, in both levels. No DLSS, no CUDA, and no shader or extension of one brand.
   Something that only lowers the delay, such as NVIDIA Reflex, may be added as an option if the picture
   does not change and the game works the same without it.
3. **Shaders are WGSL.** wgpu translates them for each system. No shader is written twice.
4. **The engine decides the colours.** Light is computed in linear RGB and the result is sRGB with 8
   bits. A picture is always drawn in a texture of the engine and then copied, so the format that a window
   offers does not change them. A window without a format of 8 bits per colour is refused with an error.
5. **One texture file for every platform.** The game compresses textures as it loads them: in BC if the
   device has it, as computers do, and if not in ASTC and in EAC, a part of ETC2, as phones do. What the
   device cannot read compressed stays whole. All of them keep about the same detail
   ([measured](graphics.md)).
6. **The simulation never depends on the processor.** No SIMD that changes a result and no sine or
   cosine of the system: `libm` computes them.
7. **What belongs to one system stays in its crate.** Graphics in `forja-render`, sound mixing in
   `forja-audio`, window, input and speakers in `forja-platform`. Rules and scenes never ask which
   system they run on.

## Platforms

"Tests" are those of `sh scripts/ci.sh native`: all but the real window and the simulated wheel.
"Code checked" is `cargo check` of the whole workspace: SDL is not compiled, and nothing is linked or run.
Windows x86-64 and macOS ARM64 run on `main` after each merge, not on pull requests.

| Platform | Graphics | Checked by CI |
|---|---|---|
| Linux x86-64 | Vulkan | Tests, window and wheel, with Mesa's software driver |
| Linux ARM64 | Vulkan | Tests, with Mesa's software driver |
| Windows x86-64 | DirectX 12 or Vulkan | Tests, one of them with a [software driver](../scripts/windows_driver.py) newer than the one of Windows |
| macOS ARM64 | Metal | Tests |
| Windows ARM64 | DirectX 12 or Vulkan | Code checked |
| macOS x86-64 | Metal | Code checked |
| Android ARM64, from Android 9 | Vulkan with the default limits of WebGPU, which leaves out some older phones | Code checked; the example is packaged and played on an emulated phone with an x86-64 processor |
| iOS ARM64, from iOS 15 | Metal | The example is packaged for real phones, and played on a simulated iPhone, which also draws the scenes of the comparison |
| Browsers with WebGPU | WebGPU | The examples give the same answer as on Linux, and the minimal one is played in Chrome with keys, a finger and sound, with a software driver |
| Consoles | One for each console | Nothing |

A game puts buttons and sticks on a touch screen in its bindings file, measured from the corners so
that they are in the same place on every screen.
`play` draws them over the picture as light circles: always on a phone, and on a computer since the
first finger. A stick has a knob that follows the finger. `capture` never shows them.

## Consoles

Building for a console needs the tools that its maker gives to licensed developers. SDL has private
versions for Nintendo Switch and PlayStation, and its public code covers Xbox. wgpu has no console, so
each one needs its own graphics code behind the interface of `forja-render`. Rule 7 is what keeps that
possible without changing a game. Code under a maker's secrecy agreement never enters this repository.
