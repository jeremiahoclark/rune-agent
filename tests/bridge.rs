use std::cell::Cell;

use rune_agent::{
    ActRequest, Action, ActionKind, ActionStep, Checked, Control, Error, Host, MAX_CONTROLS,
    MAX_INPUT_BYTES, MAX_STEPS, Projection, ResolvedStep, Role, Selector, StepFailure, act, query,
    snapshot,
};

#[derive(Default)]
struct Surface {
    generation: Cell<u64>,
    controls: Vec<Control>,
    allowed: Vec<&'static str>,
    dispatched: Vec<String>,
    permission_checks: Cell<usize>,
    change_on_allow: bool,
    grow_on_dispatch: bool,
}

impl Host for Surface {
    fn project(&self) -> Result<Projection, Error> {
        Ok(Projection {
            generation: self.generation.get(),
            controls: self.controls.clone(),
        })
    }

    fn authorize(&self, step: &ResolvedStep<'_>) -> bool {
        self.permission_checks.set(self.permission_checks.get() + 1);
        if self.change_on_allow {
            self.generation.set(self.generation.get() + 1);
        }
        self.allowed.contains(&step.control.id.as_str())
    }

    fn dispatch(&mut self, step: &ResolvedStep<'_>) -> Result<(), Error> {
        self.dispatched.push(step.control.id.clone());
        self.generation.set(self.generation.get() + 1);
        if self.grow_on_dispatch {
            self.controls = many_controls();
        }
        Ok(())
    }
}

fn play(id: impl Into<String>) -> Control {
    Control::new(id, Role::Button, "Play", true, [ActionKind::Click])
}

fn click(id: &str) -> ActionStep {
    ActionStep {
        selector: Selector::id(id),
        action: Action::Click,
    }
}

#[test]
fn discovery_combines_scope_text_role_and_public_state() {
    let host = Surface {
        controls: vec![
            Control::new("library", Role::Group, "Library", true, []),
            Control::new("ready", Role::Status, "Ready", true, []).with_parent("library"),
            Control::new("books", Role::Group, "Books", true, []).with_parent("library"),
            Control::new("first", Role::RadioButton, "First book", true, [])
                .with_parent("books")
                .with_selected(true)
                .with_checked(Checked::On),
            Control::new("elsewhere", Role::RadioButton, "Another book", true, []),
        ],
        ..Default::default()
    };

    let full = snapshot(&host).unwrap();
    let scoped = query(
        &host,
        &Selector {
            within: Some("library".into()),
            text: Some("BOOK".into()),
            role: Some(Role::RadioButton),
            ..Selector::default()
        },
    )
    .unwrap();
    assert_eq!(full.revision, scoped.revision);
    assert_eq!(scoped.controls, [full.controls[3].clone()]);
    assert_eq!(host.permission_checks.get(), 0);
    let empty = query(&host, &Selector::id("unknown")).unwrap();
    assert!(empty.controls.is_empty());
}

#[test]
fn ambiguous_and_disabled_targets_never_reach_the_gate() {
    let mut later = play("later");
    later.enabled = false;
    let mut host = Surface {
        controls: vec![play("now"), later],
        allowed: vec!["now", "later"],
        ..Default::default()
    };
    let revision = snapshot(&host).unwrap().revision;

    for (selector, error) in [
        (
            Selector {
                label: Some("Play".into()),
                ..Selector::default()
            },
            Error::Ambiguous,
        ),
        (Selector::id("later"), Error::Disabled),
        (Selector::id("unknown"), Error::NotFound),
    ] {
        let report = act(
            &mut host,
            &ActRequest {
                revision: revision.clone(),
                steps: vec![ActionStep {
                    selector,
                    action: Action::Click,
                }],
            },
        )
        .unwrap();
        assert_eq!(report.completed, 0);
        assert_eq!(report.failure, Some(StepFailure { index: 0, error }));
    }
    assert_eq!(host.permission_checks.get(), 0);
    assert!(host.dispatched.is_empty());
}

#[test]
fn a_denied_step_preserves_prior_actions_and_stops_the_batch() {
    let mut host = Surface {
        controls: vec![play("first"), play("second"), play("third")],
        allowed: vec!["first", "third"],
        ..Default::default()
    };
    let request = ActRequest {
        revision: snapshot(&host).unwrap().revision,
        steps: vec![click("first"), click("second"), click("third")],
    };
    let report = act(&mut host, &request).unwrap();
    assert_eq!(report.completed, 1);
    assert_eq!(
        report.failure,
        Some(StepFailure {
            index: 1,
            error: Error::Denied,
        })
    );
    assert_eq!(host.dispatched, ["first"]);
    assert_eq!(host.permission_checks.get(), 2);
    assert_eq!(act(&mut host, &request), Err(Error::StaleRevision));
    assert_eq!(host.permission_checks.get(), 2);
}

#[test]
fn a_gate_side_effect_cannot_dispatch_against_a_stale_projection() {
    let mut host = Surface {
        controls: vec![play("first")],
        allowed: vec!["first"],
        change_on_allow: true,
        ..Default::default()
    };
    let request = ActRequest {
        revision: snapshot(&host).unwrap().revision,
        steps: vec![click("first")],
    };
    let report = act(&mut host, &request).unwrap();
    assert_eq!(report.completed, 0);
    assert_eq!(
        report.failure,
        Some(StepFailure {
            index: 0,
            error: Error::StaleRevision,
        })
    );
    assert!(host.dispatched.is_empty());
}

fn many_controls() -> Vec<Control> {
    (0..=MAX_CONTROLS)
        .map(|index| play(index.to_string()))
        .collect()
}

#[test]
fn a_projection_over_the_limit_is_rejected_without_hiding_matches() {
    let mut host = Surface {
        controls: vec![play("first"), play("second")],
        allowed: vec!["first", "second"],
        grow_on_dispatch: true,
        ..Default::default()
    };
    let request = ActRequest {
        revision: snapshot(&host).unwrap().revision,
        steps: vec![click("first"), click("second")],
    };
    let report = act(&mut host, &request).unwrap();
    assert_eq!(report.completed, 1);
    assert_eq!(
        report.failure,
        Some(StepFailure {
            index: 1,
            error: Error::ProjectionTooLarge,
        })
    );
    assert_eq!(host.dispatched, ["first"]);
    assert_eq!(snapshot(&host), Err(Error::ProjectionTooLarge));
    assert_eq!(
        query(&host, &Selector::id("0")),
        Err(Error::ProjectionTooLarge)
    );
}

#[test]
fn invalid_hierarchies_cannot_be_selected() {
    let host = Surface {
        controls: vec![
            play("left").with_parent("right"),
            play("right").with_parent("left"),
        ],
        ..Default::default()
    };
    assert_eq!(snapshot(&host), Err(Error::InvalidProjection));
}

#[test]
fn oversized_and_malformed_requests_fail_before_any_step() {
    let mut host = Surface {
        controls: vec![play("first")],
        allowed: vec!["first"],
        ..Default::default()
    };
    let revision = snapshot(&host).unwrap().revision;
    let oversized = ActRequest {
        revision: revision.clone(),
        steps: vec![click("first"); MAX_STEPS + 1],
    };
    assert_eq!(act(&mut host, &oversized), Err(Error::InvalidStepCount));

    let oversized_text = ActRequest {
        revision,
        steps: vec![
            click("first"),
            ActionStep {
                selector: Selector::id("first"),
                action: Action::SetValue {
                    value: "x".repeat(MAX_INPUT_BYTES + 1),
                },
            },
        ],
    };
    assert_eq!(act(&mut host, &oversized_text), Err(Error::InputTooLong));
    assert!(host.dispatched.is_empty());
    assert_eq!(host.permission_checks.get(), 0);

    let invalid = Selector {
        within: Some(" ".into()),
        ..Selector::default()
    };
    assert_eq!(query(&host, &invalid), Err(Error::InvalidSelector));
    assert!(serde_json::from_str::<Selector>(r#"{"id":"first","x":2}"#).is_err());
    assert!(serde_json::from_str::<Action>(r#"{"kind":"focus","value":"text"}"#).is_err());
}

#[test]
fn transport_round_trips_opaque_revisions_and_redacts_values_from_debug() {
    let host = Surface {
        controls: vec![play("first")],
        ..Default::default()
    };
    let state = snapshot(&host).unwrap();
    let request = ActRequest {
        revision: state.revision.clone(),
        steps: vec![ActionStep {
            selector: Selector::id("first"),
            action: Action::SetValue {
                value: "draft input".into(),
            },
        }],
    };
    let encoded = serde_json::to_value(&request).unwrap();
    assert_eq!(encoded["revision"].as_str().unwrap().len(), 64);
    assert_eq!(
        serde_json::from_value::<ActRequest>(encoded).unwrap(),
        request
    );
    assert!(!format!("{request:?}").contains("draft input"));
}
