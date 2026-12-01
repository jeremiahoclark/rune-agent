use std::fmt;

use serde::{Deserialize, Serialize};

/// Maximum number of controls in a single public projection.
pub const MAX_CONTROLS: usize = 128;
/// Maximum number of steps in one action request.
pub const MAX_STEPS: usize = 8;
/// Maximum UTF-8 byte length for public IDs and scope IDs.
pub const MAX_ID_BYTES: usize = 128;
/// Maximum UTF-8 byte length for labels and text selectors.
pub const MAX_LABEL_BYTES: usize = 512;
/// Maximum UTF-8 byte length for a `set_value` argument.
pub const MAX_INPUT_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Button,
    Link,
    Text,
    TextInput,
    Checkbox,
    RadioButton,
    Slider,
    ListItem,
    Tab,
    Heading,
    Status,
    Group,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Checked {
    Off,
    On,
    Mixed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Click,
    Focus,
    SetValue,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", from = "WireAction")]
pub enum Action {
    Click,
    Focus,
    SetValue { value: String },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireAction {
    Click {},
    Focus {},
    SetValue { value: String },
}

impl From<WireAction> for Action {
    fn from(action: WireAction) -> Self {
        match action {
            WireAction::Click {} => Self::Click,
            WireAction::Focus {} => Self::Focus,
            WireAction::SetValue { value } => Self::SetValue { value },
        }
    }
}

impl Action {
    pub const fn kind(&self) -> ActionKind {
        match self {
            Self::Click => ActionKind::Click,
            Self::Focus => ActionKind::Focus,
            Self::SetValue { .. } => ActionKind::SetValue,
        }
    }
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Click => f.write_str("Click"),
            Self::Focus => f.write_str("Focus"),
            Self::SetValue { .. } => f.write_str("SetValue { value: [redacted] }"),
        }
    }
}

/// A host-declared public control. Its label and ID must be safe to share.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Control {
    pub id: String,
    pub role: Role,
    pub label: String,
    pub enabled: bool,
    pub actions: Vec<ActionKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<Checked>,
}

impl Control {
    pub fn new(
        id: impl Into<String>,
        role: Role,
        label: impl Into<String>,
        enabled: bool,
        actions: impl Into<Vec<ActionKind>>,
    ) -> Self {
        Self {
            id: id.into(),
            role,
            label: label.into(),
            enabled,
            actions: actions.into(),
            parent: None,
            selected: None,
            checked: None,
        }
    }

    pub fn with_parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    pub fn with_selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn with_checked(mut self, checked: Checked) -> Self {
        self.checked = Some(checked);
        self
    }
}

/// Combine filters with AND. IDs and labels match exactly. `text` matches a
/// case-insensitive substring of the public label. `within` matches descendants
/// of a public ID.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selector {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

impl Selector {
    pub fn id(id: impl Into<String>) -> Self {
        Self {
            id: Some(id.into()),
            ..Self::default()
        }
    }
}

/// Opaque revision of the projected surface, encoded as a hex string in JSON.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Revision(pub(crate) blake3::Hash);

impl TryFrom<String> for Revision {
    type Error = Error;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        blake3::Hash::from_hex(value)
            .map(Self)
            .map_err(|_| Error::InvalidRevision)
    }
}

impl From<Revision> for String {
    fn from(revision: Revision) -> Self {
        revision.to_string()
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Snapshot {
    pub revision: Revision,
    pub controls: Vec<Control>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActionStep {
    pub selector: Selector,
    pub action: Action,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActRequest {
    pub revision: Revision,
    pub steps: Vec<ActionStep>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ActReport {
    /// The number of steps dispatched successfully.
    pub completed: usize,
    /// The first step that failed. Later steps were left untouched.
    pub failure: Option<StepFailure>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct StepFailure {
    /// Zero-based index into the request's steps.
    pub index: usize,
    pub error: Error,
}

/// Structured errors with fixed messages so rejected requests and host errors
/// cannot echo private data.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    InvalidSelector,
    InvalidRevision,
    InvalidStepCount,
    InputTooLong,
    ProjectionTooLarge,
    InvalidProjection,
    StaleRevision,
    NotFound,
    Ambiguous,
    Disabled,
    UnsupportedAction,
    Denied,
    Host,
}

impl Error {
    /// Report a projection or dispatch failure without returning host details.
    pub const fn host() -> Self {
        Self::Host
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSelector => "invalid control selector",
            Self::InvalidRevision => "invalid snapshot revision",
            Self::InvalidStepCount => "invalid number of action steps",
            Self::InputTooLong => "action input exceeds the byte limit",
            Self::ProjectionTooLarge => "the public projection exceeds its size limit",
            Self::InvalidProjection => "invalid public projection",
            Self::StaleRevision => "the public surface has changed",
            Self::NotFound => "no public control matches the selector",
            Self::Ambiguous => "more than one control matches the selector",
            Self::Disabled => "the control is disabled",
            Self::UnsupportedAction => "the control does not offer the action",
            Self::Denied => "the host denied the action",
            Self::Host => "the host could not complete the operation",
        })
    }
}

impl std::error::Error for Error {}
