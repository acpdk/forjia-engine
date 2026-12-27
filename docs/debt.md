# Known debt

| Id | What | Why | Severity | Removed in |
|---|---|---|---|---|
| E1 | CI runs only on Linux x86-64, so equal results on other systems are not proven | Keep the first CI short | High | 0.2 |
| E2 | Pictures are only tested with Mesa's software driver | No computer with a graphics card in CI | Medium | 0.2 |
| E3 | The parsers have no fuzzing, and the logic has no mutation testing | First skeleton | Medium | 0.2 |
| E4 | No automatic check of vulnerabilities and licences of dependencies | First skeleton | Medium | 0.2 |
| E5 | `capture` opens the graphics device again for every picture | One picture per command is enough today | Low | 0.3 |
