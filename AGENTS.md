# Working on ForjIA Engine

- **No personal data**: no names, emails, user names, machine names, home paths or keys in code,
  docs, tests or commits, except the `Signed-off-by` line.
- **English only**, written for an AI agent to read: explicit, literal, one meaning per sentence.
- **Before a PR**: `sh scripts/ci.sh fast` passes; `sh scripts/ci.sh full` when you touch the
  simulation or a build profile; `python3 scripts/compare_speed.py` when you touch what is drawn or
  what runs in every tick. `ci-work` fails if pictures are more work than on `main`: make them cheaper, or say why
  they cost more in a commit, with a line `Costs-more: REASON`. Windows and macOS run after the merge: if `ci-platforms` fails on
  `main`, revert first.
- **The simulation is deterministic**: rules keep all state in `World`, get randomness from
  `World::random_u32` and never read time or files. Clippy rejects the listed functions in
  `clippy.toml`; only `play.rs`, `pretend.rs`,
  `speaking.rs` and `times.rs` of `forja-cli` read the clock. `verify` finds state that survives
  from one play to the next.
- **Only `forja-render` names wgpu, only `forja-audio` names Kira, only `forja-physics` names
  Rapier. Only `forja-platform` names SDL or the page of a browser and contains `unsafe`**, each block with a `SAFETY`
  comment. `forja-station` is the mix as a program for the sound thread of a browser, and nothing else.
- **A game looks the same everywhere**: `forja-render` follows [docs/platforms.md](docs/platforms.md).
  Nothing of one maker, and no optional feature of wgpu in the universal level.
- **Formats only grow**: a new field is optional; changing or removing one needs a new `format`.
- **A pull request** has one goal, fills in the template, and at least one of its commits carries the
  `Signed-off-by` line of the maintainer ([CONTRIBUTING.md](CONTRIBUTING.md)); `ci-fast` checks it.
- **At most two open pull requests for each agent**, of about 400 changed lines or fewer without tests
  and data: finish one before opening another.
- **The documentation says what `main` does.** The same pull request changes every document that it makes
  untrue: [CONTRIBUTING.md](CONTRIBUTING.md#documentation) says which one holds what.
- New debt goes in its own file in `docs/debt/`; a new promise goes in `docs/guarantees/` with its test.
