#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Back,
    Next,
    Skip,
    SkipAll,
}

impl Action {
    pub(super) fn from_key(key: &str, input_focused: bool) -> Option<Self> {
        match key {
            "escape" => Some(Self::Skip),
            "enter" if input_focused => Some(Self::Next),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Draft {
    pub step: usize,
    pub choices: Vec<Vec<String>>,
    pub submitted: bool,
}

impl Draft {
    pub(super) fn active(&self, step: usize) -> bool {
        !self.submitted && self.step == step
    }

    pub(super) fn navigate(&mut self, step: usize, action: Action) -> bool {
        if !self.active(step) {
            return false;
        }
        match action {
            Action::Back => self.step = step.saturating_sub(1),
            Action::SkipAll => self.submitted = true,
            Action::Skip | Action::Next => {
                if action == Action::Skip {
                    self.choices[step].clear();
                }
                if step + 1 == self.choices.len() {
                    self.submitted = true;
                } else {
                    self.step += 1;
                }
            }
        }
        true
    }
}

pub(super) fn pick(choices: &mut Vec<String>, value: &str, multi: bool) {
    if !multi {
        choices.clear();
    }
    if let Some(index) = choices.iter().position(|choice| choice == value) {
        choices.remove(index);
    } else {
        choices.push(value.to_owned());
    }
}

pub(super) fn parts(choices: &[String], typed: &str, multi: bool) -> Vec<String> {
    let typed = typed.trim();
    if !multi && !typed.is_empty() {
        return vec![typed.to_owned()];
    }
    let mut result = choices.to_vec();
    if !typed.is_empty() && !choices.iter().any(|choice| choice == typed) {
        result.push(typed.to_owned());
    }
    result
}

#[cfg(test)]
mod tests;
