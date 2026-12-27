# Known debt

| Id | What | Why | Severity | Removed in |
|---|---|---|---|---|
| E1 | CI runs only on Linux x86-64, so equal results on other systems are not proven | Keep the first CI short | High | 0.2 |
| E2 | Pictures are only tested with Mesa's software driver | No computer with a graphics card in CI | Medium | 0.2 |
| E3 | The parsers have no fuzzing, and the logic has no mutation testing | First skeleton | Medium | 0.2 |
| E4 | No automatic check of vulnerabilities and licences of dependencies | First skeleton | Medium | 0.2 |
| E5 | `capture` opens the graphics device again for every picture | One picture per command is enough today | Low | 0.3 |
| E6 | `verify` plays twice in one program, so it misses a value read once from the computer, such as an environment variable | Clippy rejects the usual functions; two programs would need a different command | Low | 0.3 |
| E7 | Scene entities have no game-specific properties, such as health | No example needs them yet; an optional field keeps old scenes valid | Medium | 0.2 |
