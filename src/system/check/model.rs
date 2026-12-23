// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The shapes of a machine check: the state of one requirement, one
//! requirement of the machine, and the whole result.

/// The state of one requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The machine meets the requirement.
    Met,
    /// The machine does not meet it, and the engine will not work without it.
    Missing,
    /// The engine works, but the machine is not set the way it should be.
    Warning
}

/// One requirement of the machine.
#[derive(Debug, Clone)]
pub struct Requirement {
    /// What the requirement is.
    pub name:  &'static str,
    /// What the machine offers.
    pub found: String,
    /// The state of the requirement.
    pub state: State,
    /// What to do when the requirement is not met.
    pub fix:   Option<String>
}

/// The result of the check.
#[derive(Debug, Clone)]
pub struct MachineCheck {
    /// Every requirement, in the order they were checked.
    pub requirements: Vec<Requirement>
}

impl MachineCheck {
    /// Whether every requirement the engine cannot do without is met.
    ///
    /// # Returns
    ///
    /// `true` when the engine can run on this machine.
    #[must_use]
    pub fn ready(&self) -> bool {
        !self
            .requirements
            .iter()
            .any(|requirement| requirement.state == State::Missing)
    }

    /// The requirements that are not met.
    ///
    /// # Returns
    ///
    /// The requirements that failed, in the order they were checked.
    #[must_use]
    pub fn failures(&self) -> Vec<&Requirement> {
        self.requirements
            .iter()
            .filter(|requirement| requirement.state != State::Met)
            .collect()
    }
}
