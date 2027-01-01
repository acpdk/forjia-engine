# Contributing

ForjIA Engine is a personal project built with LLMs. Most of the code is written by models, so the
most useful contributions are the ones that test how well that works:

- **Bug reports**, above all crashes, plays that do not repeat, and files that stop the engine
  (report security issues privately, see [SECURITY.md](SECURITY.md)).
- **Tests on real devices**: graphics cards, wheels, gamepads and speakers, which CI does not have.
- **Review and criticism** of existing code and design.
- **Small, focused pull requests.** Discuss larger changes in an issue first, since they must fit
  [the design](docs/architecture.md) and [the roadmap](docs/roadmap.md).

## Before opening a pull request

```sh
sh scripts/ci.sh fast   # format, lint, documentation and tests
sh scripts/ci.sh crates # vulnerabilities, licences and unused crates; needs cargo-deny and cargo-machete
sh scripts/ci.sh full   # the tests in an optimized build and the games in a final one, if you touch the simulation or a build profile
sh scripts/ci.sh work   # whether pictures are more work than on main, for the same
python3 scripts/compare_speed.py # whether pictures take longer than on main, if you touch what is drawn or runs in every tick
```

`work` counts instructions, so a busy computer does not change its answer, and takes about half an hour. If a change is worth
what it costs, one of its commits says it with a line `Costs-more: REASON`, and `ci-work` passes.

They need Linux; `sudo sh scripts/install-linux-packages.sh` installs the packages on Ubuntu or Debian.

Follow the rules in [AGENTS.md](AGENTS.md) and [docs/FOUNDATIONS.md](docs/FOUNDATIONS.md):

- One goal per pull request, kept small, with its own documentation updated.
- Code a person can follow: clear names, short functions, a simple structure and no needless
  tricks. Comments only for documentation (`///`, `//!`), a reason that is not evident, and
  `// SAFETY:`.
- `unsafe` only in `forja-platform`, and always with a `// SAFETY:` comment.
- Tests for every change and its limits.
- No new fixed limit, shortcut or temporary code without its own file in `docs/debt/`
  ([Known debt](docs/debt.md)).
- Propose a new external crate in an issue first: say what it does, why no crate already used does
  it, and link its repository. The project checks that it is the real crate and not a look-alike
  name, how long it has been published, who maintains it and its licence, and adds it itself.
- No private details of any machine or person: local paths, host or device names, IP addresses,
  user names, email addresses, tokens or keys.

Windows and macOS only run after a merge. If a change can behave differently there, such as one in
`forja-render` or `forja-platform`, whoever has write access runs `ci-platforms` by hand on its
branch before merging; a change from a fork is first reviewed and pushed to a branch here. If `main`
fails after a merge, revert that change first and fix it later.

Pull requests are squash-merged: the title becomes the commit's title, and every commit message,
sign-offs included, its body. Titles follow [Conventional Commits](https://www.conventionalcommits.org).

## Documentation

A change and its documentation go in the same pull request. An agent believes what it reads here, so a
sentence that is no longer true is a fault as any other.

| When a change | Update |
|---|---|
| adds, changes or removes a command, an option, a field of a file or what the rules can call | `README.md`, the manual, and the comment of the field, which `schema` shows |
| adds, replaces or takes out a technique of the picture | `docs/graphics.md` |
| changes how the parts fit, or a decision | `docs/architecture.md` |
| changes what a platform does or how it is tested | `docs/platforms.md` and `docs/FOUNDATIONS.md` |
| adds or removes a crate | `docs/dependencies.md`, and "Where things are" in `README.md` for one of the engine |
| finishes something planned | `docs/roadmap.md` |
| solves a debt, or a part of it | its row in `docs/debt.md` or `docs/debt/`: delete it, or leave what remains |
| keeps a new promise | `docs/guarantees/` |

`ci-fast` fails when the manual does not name a command, an option, a field or a crate, and when a link
leads nowhere. It cannot tell whether a sentence is true: search the documents for the names that you
changed.

## A person signs off

Using an LLM is expected here, not a problem. Say in the description which parts it wrote. But a
person always answers for the code: you have read it, you understand it, and you may submit it under
the project's licence.

You state this with the [Developer Certificate of Origin](https://developercertificate.org/): every
commit ends with a `Signed-off-by` line with your real name and the same address as the commit's
author.

```sh
git commit -s                     # adds: Signed-off-by: Your Name <you@example.org>
git rebase --signoff origin/main  # signs off commits you already made
```

A sign-off from the address of a bot or a coding assistant does not count. In a pull request from
outside the project every commit needs it, merges included, so bring your branch up to date with
`git rebase --signoff` rather than GitHub's "Update branch" button. In the project's own pull
requests, `ci-fast` checks that at least one commit carries a person's sign-off; the project signs
them off as its maintainer.

## How contributions are triaged

The project is run by one person, so contributions are filtered before anyone reads them in full.
A pull request from outside the project is closed automatically, usually within 15 minutes and with a
comment that says why, when:

- its "What and why" section is missing or shorter than 40 characters;
- it changes more than 500 lines or 50 files, or has more than 250 commits;
- a commit is not signed off by its author;
- it changes what decides how the code is checked, built or which crates it trusts: `.github/`,
  `scripts/`, any `.cargo/` directory, `Cargo.toml`, `Cargo.lock` or build script, the
  `rust-toolchain`, `deny`, `clippy` or `rustfmt` settings, `.gitattributes`,
  `docs/FOUNDATIONS.md`, `docs/guarantees.md` or `docs/guarantees/`;
- it changes what agents that work here are told or run: `AGENTS.md`, `CLAUDE.md`, `.claude/`,
  `.mcp.json` or this guide.

For the last two, open an issue instead and the project makes that part of the change.

Drafts are checked once they are marked ready. Pull requests and issues that add nothing to the code
or the design, such as cosmetic churn, untested changes or reports without a way to reproduce them,
are closed with a short note. A pull request whose checks still fail a week after it was opened is
closed.

By contributing you agree that your work is released under the
[Apache License, Version 2.0](LICENSE).
