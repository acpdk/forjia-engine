# Ideas from outside of graphics

An experiment. Not for `main`. No graphics card was used: Mesa's software driver, or a simulation.

| Idea | From | Result |
|---|---|---|
| Choose the pixels before the picture is drawn, from its work and a learned model (`forecast.rs`) | Control of machines, adaptive conformal prediction | Simulated loads, 3 seeds of 5 minutes. With fights: late pictures 0.7 % instead of 1.1 %, of which 0.5 % no way avoids, and 78 % of the pixels instead of 65 %. The size changes twice as often. Without knowing the work it is late more often than now: 1.6 % |
| Each probe pixel adds only the rays that count (`world_gather.wgsl`) | Sparse matrices of language models | All the light at once: 38 % less than `main` with one thread, most of it because each direction is computed once; 5 % less than 74ca3e6, which does that already. Pictures differ by 1 of 255 levels at most in `bounce`, and by up to 15 in 3 of every 100,000 pixels of the castle yard |
| Keep the pictures of before with 10 bits instead of 16, rounding by chance (`history_bits.py`) | Training with low precision | Numbers only. Plain rounding stops 2 levels before the right light; by chance the mean is right, with a spread of 0.1 levels. Half of the memory. Not in a shader yet: the count of pictures needs a place |
| Rays guess a double step and check it | Speculative decoding | Discarded: 5 to 10 % less in one scene, no gain on top of the sparse sums, and some pixels change by up to 42 levels |
| Low rank for the weights of the distances | Low rank matrices of language models | Discarded: with rank 16, 76 % of the matrix is wrong. For the light, rank 16 leaves 5 % |
