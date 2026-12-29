# Ideas from outside of graphics

An experiment. Not for `main`. No graphics card was used: Mesa's software driver, or a simulation.

| Idea | From | Result |
|---|---|---|
| Choose the pixels before the picture is drawn, from its work and a learned model (`forecast.rs`) | Control of machines, adaptive conformal prediction | Discarded. On the times of real pictures of claude/project-thread-8hqdbg it does not beat its rule of the last four pictures: that rule is as good with 14 % less time to spend, and in one case the forecast is late in 4 % of the pictures. Knowing the work of each picture exactly would help, but the engine does not count it, and that was not tried |
| Each probe pixel adds only the rays that count (`world_gather.wgsl`) | Sparse matrices of language models | All the light at once: 38 % less than `main` with one thread, most of it because each direction is computed once; 5 % less than 74ca3e6, which does that already. Pictures differ by 1 of 255 levels at most in `bounce`, and by up to 15 in 3 of every 100,000 pixels of the castle yard |
| Keep the pictures of before in 5 bytes for each pixel instead of 8, rounding by chance (`few_bits.wgsl`, `steady`) | Training with low precision | Works. 21 MB instead of 33 at 1920 x 1080. See below |
| Rays guess a double step and check it | Speculative decoding | Discarded: 5 to 10 % less in one scene, no gain on top of the sparse sums, and some pixels change by up to 42 levels |
| Low rank for the weights of the distances | Low rank matrices of language models | Discarded: with rank 16, 76 % of the matrix is wrong. For the light, rank 16 leaves 5 % |

## Fewer bits in `steady`

Compared with 16 bits, 240 pictures in a row (1,000 in one scene), 480 x 270, with the camera still, moving, and light that
drops by 4 %:

- Pictures differ by 0.2 to 0.25 of 255 levels on average and by 6 at most. It does not grow with time.
- From one picture to the next, pixels that change by more than 2 levels: 0.20 % and 0.20 % in `bounce`, 1.05 % and
  1.09 % in `day`, with the camera still; 7.0 % and 7.5 % in `bounce` with it moving.
- The mean is 0.1 to 0.2 levels brighter with llvmpipe and the same with SwiftShader. So the difference seems to come from how
  llvmpipe rounds 16 bits.
- Chrome and Linux give the same pictures, as `check_pictures.py` says.
- `steady` takes about 20 % more in the processor. On a graphics card fewer bytes should help, but nothing was
  measured there. Not tried: Windows, macOS, phones.
- Light above 1,000 counts as 1,000. A first try with logarithmic steps flickered more, and one with 10 bits for each colour
  failed the test of a moving camera; the two bits that are left now go to red and green.
