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

### Add to a project

`rune-agent` is installed from Git. The default `rune-runtime` feature includes `RuneHost` targeting [`anomalyco/rune`](https://github.com/anomalyco/rune) pinned to revision `45e2375524e64ba4b45ea3f1800056c8a6774f91`. Because Cargo does not inherit `[patch.crates-io]` from dependencies, include the matching Rune patches in your workspace root `Cargo.toml`:

```toml
[dependencies]
rune-agent = { git = "https://github.com/jeremiahoclark/rune-agent" }

[patch.crates-io]
wgpu-hal = { git = "https://github.com/anomalyco/rune", rev = "45e2375524e64ba4b45ea3f1800056c8a6774f91" }
naga = { git = "https://github.com/anomalyco/rune", rev = "45e2375524e64ba4b45ea3f1800056c8a6774f91" }
winit = { git = "https://github.com/anomalyco/rune", rev = "45e2375524e64ba4b45ea3f1800056c8a6774f91" }
sctk-adwaita = { git = "https://github.com/anomalyco/rune", rev = "45e2375524e64ba4b45ea3f1800056c8a6774f91" }
parley_engine = { git = "https://github.com/anomalyco/rune", rev = "45e2375524e64ba4b45ea3f1800056c8a6774f91" }
```

To use the `Host` trait and protocol types without pulling in `rune`, disable default features:

```toml
[dependencies]
rune-agent = { git = "https://github.com/jeremiahoclark/rune-agent", default-features = false }
```

## Example

Declare the Rune keys you want to expose with `RuneControl`, attach `RuneHost` with an approval closure, then call `snapshot`, `query`, and `act` (see `examples/counter.rs`):

```rust
use rune::{Cx, El, Env, Runtime, col, el, text};
use rune_agent::{
    ActRequest, Action, ActionKind, ActionStep, Role, RuneControl, RuneHost, Selector,
    act, query, snapshot,
};

#[derive(Default)]
struct Counter {
    count: u32,
}

fn view(state: &Counter, _: &mut Cx<Counter>) -> El {
    col().child(text(format!("Count: {}", state.count))).child(
        el().key("counter.increment")
            .role("button")
            .label("Increment counter")
            .size(160.0, 44.0)
            .on_press(|state: &mut Counter| state.count += 1)
            .child(text("Increment")),
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new(Counter::default(), view, (320.0, 200.0), Env::new(true, 1.0));
    runtime.frame(0.0);

    let public = [RuneControl::new(
        "increment",
        "counter.increment",
        "Increment counter",
        &[ActionKind::Click],
    )];
    let mut host = RuneHost::new(&mut runtime, &public, |_, step| {
        step.control.id == "increment" && *step.action == Action::Click
    })?;

    let _surface = snapshot(&host)?;
    let buttons = query(
        &host,
        &Selector {
            role: Some(Role::Button),
            text: Some("increment".into()),
            ..Selector::default()
        },
    )?;

    let report = act(
        &mut host,
        &ActRequest {
            revision: buttons.revision,
            steps: vec![ActionStep {
                selector: Selector::id(&buttons.controls[0].id),
                action: Action::Click,
            }],
        },
    )?;

    assert_eq!(report.completed, 1);
    assert_eq!(report.failure, None);
    assert_eq!(host.runtime().state.count, 1);
    Ok(())
}
```

## For integrators

The owning app stays in charge of what is visible and what is allowed to run.

- **Opt in to every public control.** With `RuneHost`, only authored Rune keys listed in `RuneControl` are projected, using your explicit public ID, label, and allowed `ActionKind`s; hidden nodes and password inputs are omitted. When implementing `Host` directly, `project` returns only controls and state (`enabled`, `actions`, `parent`, `selected`, `checked`) safe to share, in reading order, and bumps `Projection.generation` whenever a target changes identity without changing its other fields.
- **Gate every step.** `act` calls `Host::authorize` (or the `allow` closure on `RuneHost`) for each resolved step, then re-checks the surface revision immediately before dispatch. If the surface changed during authorization, the step fails with `stale_revision`.
- **Dispatch through app handlers.** `RuneHost` invokes Rune's semantic accessibility action and runs a zero-time frame (`runtime.frame(0.0)`) so your UI handlers apply and are visible to the next `project` call. Custom `Host::dispatch` implementations follow the same contract and return `Error::host()` on internal failures so private app details stay out of responses.
- **Bring your own transport.** `rune-agent` contains no server, daemon, or agent provider. Wrap `snapshot`, `query`, and `act` in MCP, stdio, local RPC, or an in-process test harness.

## For agent clients

Read the surface with `snapshot` or `query` to get the current controls and an opaque 64-character hex `revision` (the BLAKE3 hash of the current `Projection`). Pass that `revision` back in `ActRequest`.

Selectors combine `id` (exact), `role` (`snake_case`), `label` (exact), `text` (case-insensitive label substring), and `within` (descendants of a public ID) with AND. Action selectors must be non-empty and match exactly one control. Actions are tagged with `"kind"` (`"click"`, `"focus"`, or `"set_value"`), and unknown JSON fields are rejected.

```json
{
  "revision": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "steps": [
    {
      "selector": { "id": "search_input", "role": "text_input" },
      "action": { "kind": "set_value", "value": "rust" }
    },
    {
      "selector": { "role": "button", "text": "search", "within": "toolbar" },
      "action": { "kind": "click" }
    }
  ]
}
```

### Partial step outcomes

Request validation (step count, selector format, input length, and starting `revision`) runs before step 0 and returns an error without mutating state. Once execution starts, `act` re-projects after each step so later steps resolve against the updated UI. If a step fails, the batch stops immediately, earlier steps stay applied, later steps do not run, and `act` returns an `ActReport`:

```json
{
  "completed": 1,
  "failure": {
    "index": 1,
    "error": "disabled"
  }
}
```

When all steps succeed, `failure` is `null`. Error values use fixed `snake_case` codes (`invalid_selector`, `invalid_revision`, `invalid_step_count`, `input_too_long`, `projection_too_large`, `invalid_projection`, `stale_revision`, `not_found`, `ambiguous`, `disabled`, `unsupported_action`, `denied`, `host`) with fixed messages so rejected calls never echo private data.

Built-in bounds: up to 128 controls per projection, 8 steps per request, 128 bytes per ID, 512 bytes per label or text filter, and 4096 bytes per `set_value` input.

## License

Licensed under the [MIT License](./LICENSE).
