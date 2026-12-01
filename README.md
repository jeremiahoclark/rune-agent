# rune-agent

A host-controlled semantic bridge that lets agents inspect and operate Rune apps through explicit public controls.

`rune-agent` is a Rust library (`#![forbid(unsafe_code)]`) built around three operations: `snapshot`, `query`, and `act`. It embeds inside your app and leaves transport, authentication, and model providers to you.

## Quick start

Requires Rust 1.99+ (Edition 2024). Clone the repository to run the counter example and test suite:

```bash
git clone https://github.com/jeremiahoclark/rune-agent.git
cd rune-agent
cargo run --example counter
cargo test --all-targets
```

The example runs a native Rune counter headlessly. It finds the increment button, clicks it through Rune’s handler, and checks the result. [Read the example](./examples/counter.rs).

## How it works

| Operation | What it does |
| --- | --- |
| `snapshot` | Returns the controls the app exposes and a revision for that view. |
| `query` | Finds public controls by ID, role, label, or parent scope. |
| `act` | Resolves a sequence of actions against the current UI. The app approves each step before it runs. |

For an existing Rune app, declare its public keys with `RuneControl` and attach `RuneHost` to the runtime. If your app owns its event loop, implement the `Host` trait to expose the same operations. Your app chooses the transport and agent provider. [Integration guide and JSON examples](./docs/integration.md).

## License

Licensed under the [MIT License](./LICENSE).
