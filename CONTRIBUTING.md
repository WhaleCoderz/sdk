# Contributing

Thanks for helping with the WhaleCoderz SDK.

By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md).
Report security problems as described in [SECURITY.md](SECURITY.md), not in
public issues.

## Rules and commands

[AGENTS.md](AGENTS.md) is the single source of truth for the rules every
library keeps, the layout, the commands to run and the definition of done.
Read it first. This file does not repeat it.

## What you need

Rust for the host checks. For the Android checks, `cargo-ndk` and the
Android NDK; for the Java, JDK 17 and the Android SDK. No phone is needed
for the checks: each library's `fake` feature stands in for its SDK on a
desktop.

## Commits

Commit subjects follow conventional commits:
`feat|fix|refactor|docs|test|chore|perf|ci: <description>`, with an
optional scope and `!` for breaking changes.

## Changing a library

Change the Rust and the Java of a library in the same pull request. Update
its README when the order of use, a console step or a trap changes. A new
version of an SDK underneath goes in `gradle/libs.versions.toml`.

## Pull requests

Write the test first, keep functions and files small, and complete the
checklist in the pull request template. Pull requests are merged as merge
commits.
