use rune::{Cx, El, Env, Runtime, col, el, text};
use rune_agent::{
    ActRequest, Action, ActionKind, ActionStep, Role, RuneControl, RuneHost, Selector, act, query,
    snapshot,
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
    let mut runtime = Runtime::new(
        Counter::default(),
        view,
        (320.0, 200.0),
        Env::new(true, 1.0),
    );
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

    let before = snapshot(&host)?;
    println!("Snapshot\n{}", serde_json::to_string_pretty(&before)?);

    let buttons = query(
        &host,
        &Selector {
            role: Some(Role::Button),
            text: Some("increment".into()),
            ..Selector::default()
        },
    )?;
    println!("Query\n{}", serde_json::to_string_pretty(&buttons)?);
    assert_eq!(buttons.controls.len(), 1);

    let step = ActionStep {
        selector: Selector::id(&buttons.controls[0].id),
        action: Action::Click,
    };
    let report = act(
        &mut host,
        &ActRequest {
            revision: buttons.revision,
            steps: vec![step.clone(), step],
        },
    )?;
    println!("Act\n{}", serde_json::to_string_pretty(&report)?);
    assert_eq!(report.completed, 2);
    assert_eq!(host.runtime().state.count, 2);
    println!("Counter after two presses: {}", host.runtime().state.count);
    Ok(())
}
