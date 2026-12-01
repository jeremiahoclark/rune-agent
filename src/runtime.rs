use std::collections::{HashMap, HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

use rune::Runtime;
use rune::accesskit::{Action as AkAction, ActionData, NodeId, Role as AkRole, Toggled};

use crate::service::{valid_id, valid_text};
use crate::{
    Action, ActionKind, Checked, Control, Error, Host, MAX_CONTROLS, MAX_LABEL_BYTES, Projection,
    ResolvedStep, Role,
};

/// Permission to project a single authored Rune key.
///
/// The public ID and label are supplied independently of the Rune tree. Only
/// the declared actions can be offered, and Rune must support each action.
#[derive(Clone, Copy, Debug)]
pub struct RuneControl<'a> {
    id: &'a str,
    key: &'a str,
    label: &'a str,
    actions: &'a [ActionKind],
}

impl<'a> RuneControl<'a> {
    pub const fn new(id: &'a str, key: &'a str, label: &'a str, actions: &'a [ActionKind]) -> Self {
        Self {
            id,
            key,
            label,
            actions,
        }
    }
}

static NEXT_SCOPE: AtomicU64 = AtomicU64::new(1);

/// A host for an application that owns a Rune runtime.
///
/// Build a current Rune frame before calling the bridge. The bridge borrows one
/// runtime and keeps its own revision scope for as long as it is attached. Run
/// it on the runtime's owning thread. Each dispatched action runs a zero-time
/// Rune frame to apply the same handlers as ordinary UI input.
pub struct RuneHost<'a, S: 'static, F> {
    runtime: &'a mut Runtime<S>,
    controls: &'a [RuneControl<'a>],
    allow: F,
    scope: u64,
    version: u64,
}

impl<'a, S: 'static, F> RuneHost<'a, S, F>
where
    F: Fn(&S, &ResolvedStep<'_>) -> bool,
{
    pub fn new(
        runtime: &'a mut Runtime<S>,
        controls: &'a [RuneControl<'a>],
        allow: F,
    ) -> Result<Self, Error> {
        if controls.len() > MAX_CONTROLS {
            return Err(Error::ProjectionTooLarge);
        }

        let mut ids = HashSet::with_capacity(controls.len());
        let mut keys = HashSet::with_capacity(controls.len());
        for control in controls {
            if !valid_id(control.id)
                || !valid_id(control.key)
                || !valid_text(control.label, MAX_LABEL_BYTES)
            {
                return Err(Error::InvalidProjection);
            }
            if !ids.insert(control.id) || !keys.insert(control.key) {
                return Err(Error::Ambiguous);
            }
            let mut actions = HashSet::with_capacity(3);
            for action in control.actions {
                if !actions.insert(action) {
                    return Err(Error::InvalidProjection);
                }
            }
        }

        Ok(Self {
            runtime,
            controls,
            allow,
            scope: NEXT_SCOPE.fetch_add(1, Ordering::Relaxed),
            version: 0,
        })
    }

    /// Access the app's runtime between bridge calls on its owning thread.
    pub fn runtime(&self) -> &Runtime<S> {
        self.runtime
    }

    /// Drive the app's runtime between bridge calls, invalidating prior revisions.
    pub fn runtime_mut(&mut self) -> &mut Runtime<S> {
        self.version = self.version.wrapping_add(1);
        self.runtime
    }
}

impl<S: 'static, F> Host for RuneHost<'_, S, F>
where
    F: Fn(&S, &ResolvedStep<'_>) -> bool,
{
    fn project(&self) -> Result<Projection, Error> {
        let tree = self.runtime.accessibility_tree();
        let manifest: HashMap<_, _> = self.controls.iter().map(|spec| (spec.key, spec)).collect();
        let mut seen = HashSet::with_capacity(manifest.len());
        let mut visible = Vec::with_capacity(manifest.len());
        for (id, node) in &tree.nodes {
            let Some(spec) = node.author_id().and_then(|key| manifest.get(key)) else {
                continue;
            };
            // Rune dispatches by authored key. Count every match before applying
            // visibility rules so native lookup cannot select a different node.
            if !seen.insert(spec.key) {
                return Err(Error::Ambiguous);
            }
            if !node.is_hidden() && node.role() != AkRole::PasswordInput {
                visible.push((*id, node, *spec));
            }
        }

        let public_ids: HashMap<_, _> =
            visible.iter().map(|(id, _, spec)| (*id, spec.id)).collect();
        let parents: HashMap<_, _> = tree
            .nodes
            .iter()
            .flat_map(|(id, node)| node.children().iter().map(|child| (*child, *id)))
            .collect();
        let mut identity = DefaultHasher::new();
        self.scope.hash(&mut identity);
        self.version.hash(&mut identity);
        let controls = visible
            .into_iter()
            .map(|(id, node, spec)| {
                id.hash(&mut identity);
                let role = public_role(node.role());
                let enabled = !node.is_disabled();
                let actions: Vec<_> = spec
                    .actions
                    .iter()
                    .copied()
                    .filter(|kind| node.supports_action(native_action(*kind)))
                    .filter(|kind| *kind != ActionKind::SetValue || role == Role::TextInput)
                    .collect();
                let mut control = Control::new(spec.id, role, spec.label, enabled, actions);
                control.selected = node.is_selected();
                control.checked = node.toggled().map(|value| match value {
                    Toggled::False => Checked::Off,
                    Toggled::True => Checked::On,
                    Toggled::Mixed => Checked::Mixed,
                });
                control.parent = public_parent(id, &parents, &public_ids).map(str::to_owned);
                control
            })
            .collect();

        Ok(Projection {
            generation: identity.finish(),
            controls,
        })
    }

    fn authorize(&self, step: &ResolvedStep<'_>) -> bool {
        (self.allow)(&self.runtime.state, step)
    }

    fn dispatch(&mut self, step: &ResolvedStep<'_>) -> Result<(), Error> {
        let spec = self
            .controls
            .iter()
            .find(|spec| spec.id == step.control.id)
            .ok_or(Error::NotFound)?;
        let data = match step.action {
            Action::SetValue { value } => Some(ActionData::Value(value.as_str().into())),
            Action::Click | Action::Focus => None,
        };
        if !self
            .runtime
            .accessibility_action(spec.key, native_action(step.action.kind()), data)
        {
            return Err(Error::host());
        }

        self.version = self.version.wrapping_add(1);
        self.runtime.frame(0.0);
        Ok(())
    }
}

fn public_parent<'a>(
    id: NodeId,
    parents: &HashMap<NodeId, NodeId>,
    public_ids: &HashMap<NodeId, &'a str>,
) -> Option<&'a str> {
    let mut current = id;
    while let Some(parent) = parents.get(&current) {
        if let Some(id) = public_ids.get(parent) {
            return Some(id);
        }
        current = *parent;
    }
    None
}

const fn native_action(kind: ActionKind) -> AkAction {
    match kind {
        ActionKind::Click => AkAction::Click,
        ActionKind::Focus => AkAction::Focus,
        ActionKind::SetValue => AkAction::SetValue,
    }
}

const fn public_role(role: AkRole) -> Role {
    match role {
        AkRole::Button | AkRole::DefaultButton => Role::Button,
        AkRole::Link => Role::Link,
        AkRole::Label | AkRole::Paragraph => Role::Text,
        AkRole::TextInput
        | AkRole::MultilineTextInput
        | AkRole::SearchInput
        | AkRole::EditableComboBox => Role::TextInput,
        AkRole::CheckBox | AkRole::Switch => Role::Checkbox,
        AkRole::RadioButton => Role::RadioButton,
        AkRole::Slider => Role::Slider,
        AkRole::ListItem | AkRole::ListBoxOption | AkRole::TreeItem => Role::ListItem,
        AkRole::Tab => Role::Tab,
        AkRole::Heading => Role::Heading,
        AkRole::Status | AkRole::Alert => Role::Status,
        AkRole::Group | AkRole::List | AkRole::Pane | AkRole::RadioGroup => Role::Group,
        _ => Role::Other,
    }
}
