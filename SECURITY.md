# Security

ForjIA Engine is an early project, mostly written by LLMs, and it has never had an external
security audit. Security reports are very welcome.

## Reporting a vulnerability

Report it privately through GitHub's
[private vulnerability reporting](https://github.com/acpdk/forjia-engine/security/advisories/new)
(the **Security** tab of this repository, **Report a vulnerability**). Do not open a public issue
for something that could be exploited.

Useful details are the commit you tested, how to reproduce it (a command and its files, or a test)
and what an attacker gains.

## What to expect

This is a personal project, so there is no fixed response time. Reports are read and answered in
the private advisory. An exploitable issue stays private until its fix is merged; then the advisory
is published, with credit unless you prefer otherwise.

## Scope

Only the latest `main` is supported. Everything in the repository is in scope. What the engine
protects from, and what it trusts, is in the
[security model](docs/FOUNDATIONS.md#security-model).
