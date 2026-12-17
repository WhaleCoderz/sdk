## Summary

<!-- What changes and why. -->

## Checklist

The rules and the definition of done are in [AGENTS.md](../AGENTS.md).

- [ ] Commit subjects are conventional: `feat|fix|refactor|docs|test|chore|perf|ci: <description>`
- [ ] Tests were written first and cover the change
- [ ] `cargo fmt --all --check` passes
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings` passes
- [ ] `cargo test --workspace --all-features` passes, the library rules (`sdk-checks`) included
- [ ] The Android clippy (`cargo ndk`, in AGENTS.md) passes
- [ ] `./gradlew compileReleaseJavaWithJavac` passes
- [ ] The Rust and the Java of each library changed together, and its README is updated
- [ ] No keys, ids of a real app, tokens or receipts are committed
