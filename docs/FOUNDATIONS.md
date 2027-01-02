# Foundations

What every change to ForjIA Engine keeps, what the engine protects from, and which check covers
what. How the parts fit is in [architecture.md](architecture.md).

## What every change keeps

- **An agent can do everything alone.** Levels are text, every command answers in JSON, and a mistake
  comes with its place and its fix.
- **A game repeats exactly.** The same scene and inputs give the same game on every system.
- **A game looks the same everywhere**, by the rules of [platforms.md](platforms.md).
- **A person's input waits as little as possible**: no picture, sound or file delays it.

The promises behind these are in [guarantees.md](guarantees.md) and `guarantees/`, each with its tests. What is
promised but incomplete is in [debt.md](debt.md) and `debt/`.

## Security model

| Input | Threat | Defence |
|---|---|---|
| Scenes, input logs, bindings and sound lists | A damaged or hostile file stops the program or exhausts it | Every field is validated at the edge, with limits, and a mistake is an answer, not a crash |
| Saved games | A damaged file stops the program | Every field has its type and the size of the file its limit. What it asks for beyond the limits of a scene is not checked (E101) |
| Images, fonts, grounds, copies and materials of a scene | The same | Limits on their size, and links that leave the folder are refused. A material is a program for the graphics card: `check` refuses what some card does not have, but not a loop that takes too long |
| Models and their textures | The same, and reading files outside the folder of the scene | Limits are checked before the memory is used, links that leave the folder are refused, and a model cannot name another file |
| Sound files | A damaged or huge file stops the program or fills the memory | Decoded before the game starts, with a limit on the size of the file and on the seconds of sound. The limit of seconds is checked after decoding (E17), and a file outside the folder is accepted (E36) |
| Packets of a game played over a network | A damaged or invented one stops the program, or does what no player can | Each is read whole or refused, with limits on what it may ask for; the server decides when each tick is played. Who sends each packet is what the connection says |
| Connections of a game played over a network | Somebody reads or changes what is said, passes for the server, or comes a thousand times to fill it | Only in `forja-connect`, which a game has to ask for: encrypted with QUIC and TLS 1.3, a server known by its fingerprint or by the system, a limit of visitors, 16 from one address, 5 seconds to come in and 256 packets of each waiting. A flood that fills the line of the computer is not stopped here |
| Dependencies | A malicious or withdrawn release | Exact versions with hashes in `Cargo.lock`, no release younger than 7 days, and few crates, each with its reason in [dependencies.md](dependencies.md) |
| Pull requests from outside | Code that weakens its own checks | [CONTRIBUTING.md](../CONTRIBUTING.md) says which files only the project changes; a workflow that never runs the code of the pull request closes the rest |

The rules of a game are Rust code compiled into it, so they are trusted: the engine does not protect
the computer from the game's own author. The engine collects nothing and
opens no network connection, except in two cases: a game that uses `forja-connect`, and `bot`, which connects to the
program that asked for it, only at an address of the same computer. `unsafe` is only in `forja-platform`, each block
with a `// SAFETY:` comment.

There has been no external security audit. Reports go through [SECURITY.md](../SECURITY.md).

## What checks what

| Check | Where | Covers |
|---|---|---|
| Sign-off | `ci-fast` | A person answers for each pull request |
| `scripts/check_repository.py` | `ci-fast` | Every guarantee names tests that exist, every debt row that is named exists, each file of `docs/debt/` holds the row it is named after, every link of a document leads somewhere, the manual names every crate, no code file over 1,500 lines, no hidden character or conflict marker, every text file in UTF-8 |
| `cargo deny`, `cargo machete` | `ci-fast` | Known vulnerabilities, withdrawn versions, licences, two versions of one crate, unused crates |
| `scripts/check_crates.py` | `ci-fast`, and `dependencies` every week | No new crate version younger than 7 days; no direct one more than 30 days behind its latest stable release |
| `rustfmt`, `clippy` and `rustdoc`, with warnings as errors | `ci-fast` | Format, unchecked arithmetic and indexing, ignored errors, functions that make a game differ between computers, documentation |
| Tests in a development build, and a window played with the keyboard | `ci-fast` | Behaviour on Linux x86-64 |
| Tests in an optimized build, those of the games in a final build, and a wheel that Linux simulates | `ci-full` | The same game in both builds; forces |
| Every test in a final build | `ci-full`, every night | What only the slow link of a final build changes in the engine |
| `scripts/check_published.py` | `ci-full`, every night | The program that players get tells no folder of the computer that built it, has no command that only serves to make a game, and still says the file of a panic |
| Tests on Windows, macOS and Linux ARM64, `cargo check` for phones and other processors, the example played on an emulated Android and a simulated iPhone, and the examples in Chrome | `ci-platforms` | The same game on every system |
| `scripts/compare_work.py` | `ci-work`, on pull requests that touch `crates/` or the scenes | A change that makes the pictures of the scenes of `scripts/pictures/` more work, by instructions and not by time: to prepare a game, its first picture, the middle one and the worst one. A cost that is known is told with a line `Costs-more: REASON` in a commit |
| `scripts/slow_tests.py` | `slow-tests`, after each `ci-platforms` on `main` | Tests that take over 2.5 times as long on Windows as in the runs before, and a run of Windows that was cut |

On a pull request `ci-platforms` leaves out Windows, macOS and the simulated iPhone, which run on `main` after each merge.
Compiled libraries are cached: only runs outside pull requests save them.

`sh scripts/ci.sh` runs the same steps locally, except the sign-off, the age of
the crates and the tests of `.github/scripts`.

## Code size

Functions stay short and do one thing; a file holds one responsibility: aim for under 300 lines and
split above 500. CI refuses a code file over 1,500 lines.

## Repository

The settings are those of `scripts/github-settings.sh`. An administrator runs it once, and again
after changing it. With them `main` takes changes only through pull requests, squash-merged with
linear history, after `ci-fast` and `ci-full` pass on a branch that is up to date, and nobody can
bypass that. Dependabot, secret scanning with push protection, private vulnerability reports and
CodeQL are on, and workflows from outside contributors wait for approval.
