# Working on rune-agent

Start with README.md. Run `cargo run --example counter` to see the bridge operate a Rune control. Run `cargo fmt --check`, `cargo test --all-targets`, and `cargo clippy --all-targets -- -D warnings` before submitting a change.

Treat the JSON seen by a client as part of the public API. Keep examples executable when changing that API. Expose only controls and fields the host opts into. Dispatch an allowed action through the same handler used by the app, and report which step failed if a batch stops early.
