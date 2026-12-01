use std::collections::HashMap;

use serde::Serialize;

use crate::model::*;

/// An app's current public surface. Increment `generation` when a public
/// target changes identity without changing any other projected fields. Use
/// a distinct generation for different surfaces with identical controls.
#[derive(Clone, Debug, Serialize)]
pub struct Projection {
    pub generation: u64,
    pub controls: Vec<Control>,
}

/// The one public control and action the host is being asked to approve.
#[derive(Debug)]
#[non_exhaustive]
pub struct ResolvedStep<'a> {
    pub control: &'a Control,
    pub action: &'a Action,
}

/// Keeps projection, permission decisions and UI handlers in the owning app.
///
/// Project the current controls in reading order. Include only IDs, labels and
/// state safe to disclose. Authorize every mutation explicitly. A dispatch
/// must return with its effects visible to the next `project` call.
pub trait Host {
    fn project(&self) -> Result<Projection, Error>;
    fn authorize(&self, step: &ResolvedStep<'_>) -> bool;
    fn dispatch(&mut self, step: &ResolvedStep<'_>) -> Result<(), Error>;
}

/// Read the bounded public surface with its revision.
pub fn snapshot(host: &(impl Host + ?Sized)) -> Result<Snapshot, Error> {
    let projection = host.project()?;
    let (revision, _) = inspect(&projection)?;
    Ok(Snapshot {
        revision,
        controls: projection.controls,
    })
}

/// Find all public controls matching the filters, in projection order.
pub fn query(host: &(impl Host + ?Sized), selector: &Selector) -> Result<Snapshot, Error> {
    validate_selector(selector)?;
    let projection = host.project()?;
    let (revision, indexes) = inspect(&projection)?;
    let matching = matches(selector, &projection.controls, &indexes)
        .cloned()
        .collect();
    Ok(Snapshot {
        revision,
        controls: matching,
    })
}

/// Validate the request and its starting revision, then resolve, authorize and
/// dispatch each step in order against the current surface. A failed step
/// stops the batch. Effects from earlier steps stay applied.
pub fn act(host: &mut (impl Host + ?Sized), request: &ActRequest) -> Result<ActReport, Error> {
    if !(1..=MAX_STEPS).contains(&request.steps.len()) {
        return Err(Error::InvalidStepCount);
    }
    for step in &request.steps {
        validate_selector(&step.selector)?;
        if step.selector == Selector::default() {
            return Err(Error::InvalidSelector);
        }
        if let Action::SetValue { value } = &step.action
            && value.len() > MAX_INPUT_BYTES
        {
            return Err(Error::InputTooLong);
        }
    }

    let mut projection = host.project()?;
    for (index, step) in request.steps.iter().enumerate() {
        let (revision, indexes) = match inspect(&projection) {
            Ok(current) => current,
            Err(error) if index == 0 => return Err(error),
            Err(error) => return Ok(stopped(index, error)),
        };
        if index == 0 && revision != request.revision {
            return Err(Error::StaleRevision);
        }
        if let Err(error) = dispatch(host, &projection.controls, &indexes, &revision, step) {
            return Ok(stopped(index, error));
        }

        if index + 1 < request.steps.len() {
            match host.project() {
                Ok(next) => projection = next,
                Err(error) => return Ok(stopped(index + 1, error)),
            }
        }
    }

    Ok(ActReport {
        completed: request.steps.len(),
        failure: None,
    })
}

fn stopped(index: usize, error: Error) -> ActReport {
    ActReport {
        completed: index,
        failure: Some(StepFailure { index, error }),
    }
}

fn dispatch(
    host: &mut (impl Host + ?Sized),
    controls: &[Control],
    indexes: &HashMap<&str, usize>,
    revision: &Revision,
    step: &ActionStep,
) -> Result<(), Error> {
    let mut targets = matches(&step.selector, controls, indexes);
    let control = targets.next().ok_or(Error::NotFound)?;
    if targets.next().is_some() {
        return Err(Error::Ambiguous);
    }
    if !control.enabled {
        return Err(Error::Disabled);
    }
    if !control.actions.contains(&step.action.kind()) {
        return Err(Error::UnsupportedAction);
    }

    let resolved = ResolvedStep {
        control,
        action: &step.action,
    };
    if !host.authorize(&resolved) {
        return Err(Error::Denied);
    }
    if inspect(&host.project()?)?.0 != *revision {
        return Err(Error::StaleRevision);
    }
    host.dispatch(&resolved)
}

fn inspect(projection: &Projection) -> Result<(Revision, HashMap<&str, usize>), Error> {
    let indexes = validate_projection(projection)?;
    let mut hash = blake3::Hasher::new();
    serde_json::to_writer(&mut hash, projection).map_err(|_| Error::InvalidProjection)?;
    Ok((Revision(hash.finalize()), indexes))
}

pub(crate) fn valid_id(value: &str) -> bool {
    valid_text(value, MAX_ID_BYTES) && !value.chars().any(char::is_control)
}

pub(crate) fn valid_text(value: &str, max: usize) -> bool {
    value.len() <= max && !value.trim().is_empty()
}

fn validate_selector(selector: &Selector) -> Result<(), Error> {
    if selector.id.as_deref().is_some_and(|id| !valid_id(id))
        || selector.within.as_deref().is_some_and(|id| !valid_id(id))
        || selector
            .label
            .as_deref()
            .is_some_and(|label| !valid_text(label, MAX_LABEL_BYTES))
        || selector
            .text
            .as_deref()
            .is_some_and(|text| !valid_text(text, MAX_LABEL_BYTES))
    {
        return Err(Error::InvalidSelector);
    }
    Ok(())
}

fn validate_projection(projection: &Projection) -> Result<HashMap<&str, usize>, Error> {
    let controls = &projection.controls;
    if controls.len() > MAX_CONTROLS {
        return Err(Error::ProjectionTooLarge);
    }

    let mut indexes = HashMap::with_capacity(controls.len());
    for (index, control) in controls.iter().enumerate() {
        if control.label.len() > MAX_LABEL_BYTES || control.actions.len() > 3 {
            return Err(Error::ProjectionTooLarge);
        }
        if !valid_id(&control.id) || control.label.trim().is_empty() {
            return Err(Error::InvalidProjection);
        }
        if indexes.insert(control.id.as_str(), index).is_some() {
            return Err(Error::Ambiguous);
        }
        for (index, action) in control.actions.iter().enumerate() {
            if control.actions[..index].contains(action) {
                return Err(Error::InvalidProjection);
            }
        }
    }

    for control in controls {
        let mut parent = control.parent.as_deref();
        let mut depth = 0;
        while let Some(id) = parent {
            if depth >= controls.len() || !valid_id(id) {
                return Err(Error::InvalidProjection);
            }
            let index = *indexes.get(id).ok_or(Error::InvalidProjection)?;
            parent = controls[index].parent.as_deref();
            depth += 1;
        }
    }
    Ok(indexes)
}

fn matches<'a>(
    selector: &'a Selector,
    controls: &'a [Control],
    indexes: &'a HashMap<&str, usize>,
) -> impl Iterator<Item = &'a Control> + 'a {
    let text = selector.text.as_deref().map(str::to_lowercase);
    controls.iter().filter(move |control| {
        selector.id.as_ref().is_none_or(|id| control.id == *id)
            && selector.role.is_none_or(|role| control.role == role)
            && selector
                .label
                .as_ref()
                .is_none_or(|label| control.label == *label)
            && text
                .as_ref()
                .is_none_or(|text| control.label.to_lowercase().contains(text))
            && selector.within.as_deref().is_none_or(|scope| {
                let mut parent = control.parent.as_deref();
                while let Some(id) = parent {
                    if id == scope {
                        return true;
                    }
                    parent = controls[indexes[id]].parent.as_deref();
                }
                false
            })
    })
}
