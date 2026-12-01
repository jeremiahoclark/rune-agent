#![cfg(feature = "rune-runtime")]

use std::cell::Cell;

use rune::{Cx, El, Env, Runtime, TextEdit, col, edit_access, el, text, text_input, tok};
use rune_agent::{
    ActRequest, Action, ActionKind, ActionStep, Checked, Error, Role, RuneControl, RuneHost,
    Selector, StepFailure, act, query, snapshot,
};

struct State {
    primary_presses: usize,
    other_presses: usize,
    field: TextEdit,
    password: TextEdit,
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    col()
        .key("internal-group")
        .label("Private group name")
        .child(
            el().key("internal-primary")
                .role("checkbox")
                .label("Internal primary")
                .size(120.0, 32.0)
                .focusable(true)
                .checked(state.primary_presses > 0)
                .on_press(|state: &mut State| state.primary_presses += 1),
        )
        .child(
            el().key("internal-other")
                .role("button")
                .label("Internal other")
                .size(120.0, 32.0)
                .disabled(state.primary_presses > 0)
                .on_press(|state: &mut State| state.other_presses += 1),
        )
        .child(
            text_input(&state.field, tok::type_::BODY)
                .key("internal-editor")
                .label("Private editor name")
                .size(120.0, 32.0)
                .on_edit(edit_access(|state: &mut State| &mut state.field)),
        )
        .child(
            text_input(&state.password, tok::type_::BODY)
                .key("internal-password")
                .label("Private password name")
                .size(120.0, 32.0)
                .on_edit(edit_access(|state: &mut State| &mut state.password)),
        )
        .child(
            col().a11y_hidden().child(
                text("Private hidden text")
                    .key("internal-hidden")
                    .label("Private hidden label"),
            ),
        )
        .child(text("Private unlisted text").key("internal-unlisted"))
}

fn runtime() -> Runtime<State> {
    let mut runtime = Runtime::new(
        State {
            primary_presses: 0,
            other_presses: 0,
            field: TextEdit::new("Private editor value"),
            password: TextEdit::new("Private password value").secure(),
        },
        view,
        (360.0, 240.0),
        Env::new(true, 1.0),
    );
    runtime.frame(0.0);
    runtime
}

const MANIFEST: &[RuneControl<'_>] = &[
    RuneControl::new("group", "internal-group", "Controls", &[]),
    RuneControl::new(
        "primary",
        "internal-primary",
        "Toggle",
        &[ActionKind::Click],
    ),
    RuneControl::new("other", "internal-other", "Other", &[ActionKind::Click]),
    RuneControl::new(
        "editor",
        "internal-editor",
        "Edit note",
        &[ActionKind::SetValue, ActionKind::Focus],
    ),
    RuneControl::new(
        "password",
        "internal-password",
        "Password",
        &[ActionKind::SetValue],
    ),
    RuneControl::new("hidden", "internal-hidden", "Hidden", &[ActionKind::Click]),
];

fn step(id: &str, action: Action) -> ActionStep {
    ActionStep {
        selector: Selector::id(id),
        action,
    }
}

#[test]
fn projection_reads_real_roles_and_state_without_revealing_values_or_raw_labels() {
    let mut runtime = runtime();
    let raw = runtime.accessibility_json().to_string();
    assert!(raw.contains("Private editor value"));
    assert!(raw.contains("Private password name"));
    assert!(!raw.contains("Private password value"));

    let host = RuneHost::new(&mut runtime, MANIFEST, |_, _| false).unwrap();
    let public = snapshot(&host).unwrap();
    let json = serde_json::to_string(&public).unwrap();
    assert!(!json.contains("Private"));
    assert!(!json.contains("internal-"));
    assert!(!json.contains("password"));
    assert!(!json.contains("hidden"));
    assert_eq!(
        public
            .controls
            .iter()
            .map(|control| control.id.as_str())
            .collect::<Vec<_>>(),
        ["group", "primary", "other", "editor"]
    );

    let found = query(
        &host,
        &Selector {
            role: Some(Role::Checkbox),
            within: Some("group".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(found.controls[0].checked, Some(Checked::Off));
    assert_eq!(found.controls[0].parent.as_deref(), Some("group"));
    assert_eq!(found.controls[0].actions, [ActionKind::Click]);
}

#[test]
fn allowed_actions_change_real_rune_state_and_a_newly_disabled_step_stops_the_batch() {
    let mut runtime = runtime();
    let authorizations = Cell::new(0);
    let mut host = RuneHost::new(&mut runtime, MANIFEST, |_, _| {
        authorizations.set(authorizations.get() + 1);
        true
    })
    .unwrap();
    let before = snapshot(&host).unwrap();
    let request = ActRequest {
        revision: before.revision,
        steps: vec![
            step("primary", Action::Click),
            step("other", Action::Click),
            step("primary", Action::Click),
        ],
    };
    let report = act(&mut host, &request).unwrap();
    assert_eq!(report.completed, 1);
    assert_eq!(
        report.failure,
        Some(StepFailure {
            index: 1,
            error: Error::Disabled,
        })
    );
    assert_eq!(host.runtime().state.primary_presses, 1);
    assert_eq!(host.runtime().state.other_presses, 0);
    assert_eq!(authorizations.get(), 1);
    assert_eq!(act(&mut host, &request), Err(Error::StaleRevision));

    let state = query(&host, &Selector::id("primary")).unwrap();
    assert_eq!(state.controls[0].checked, Some(Checked::On));
}

#[test]
fn focus_and_set_value_use_runes_input_path() {
    let mut runtime = runtime();
    let mut host = RuneHost::new(&mut runtime, MANIFEST, |_, step| {
        step.control.id == "editor"
    })
    .unwrap();
    let before = snapshot(&host).unwrap();
    let report = act(
        &mut host,
        &ActRequest {
            revision: before.revision.clone(),
            steps: vec![
                step("editor", Action::Focus),
                step(
                    "editor",
                    Action::SetValue {
                        value: "New note".into(),
                    },
                ),
            ],
        },
    )
    .unwrap();

    assert_eq!(report.completed, 2);
    assert_eq!(
        host.runtime().presented_focus_key(),
        Some("internal-editor")
    );
    assert_eq!(host.runtime().state.field.text, "New note");
    let after = snapshot(&host).unwrap();
    assert_eq!(before.controls, after.controls);
    assert_ne!(before.revision, after.revision);
    assert!(!serde_json::to_string(&after).unwrap().contains("New note"));
}

#[test]
fn duplicated_rune_author_keys_fail_closed_across_scopes() {
    fn duplicates(_: &(), _: &mut Cx<()>) -> El {
        let shared = || {
            el().key("same-key")
                .role("button")
                .label("Button")
                .size(100.0, 24.0)
                .on_press(|_: &mut ()| panic!("ambiguous handler ran"))
        };
        col()
            .child(col().key("left").child(shared()))
            .child(col().key("right").child(shared()))
    }

    let mut runtime = Runtime::new((), duplicates, (240.0, 140.0), Env::new(true, 1.0));
    runtime.frame(0.0);
    let controls = [RuneControl::new(
        "button",
        "same-key",
        "Button",
        &[ActionKind::Click],
    )];
    let host = RuneHost::new(&mut runtime, &controls, |_, _| true).unwrap();
    assert_eq!(snapshot(&host), Err(Error::Ambiguous));
}
