//! Shared state: the pill state machine, commands and config.

pub mod agent;
pub mod catalog;
pub mod cmd_docs;
pub mod cmd_files;
pub mod cmd_system;
pub mod cmd_tools;
pub mod cmd_window;
pub mod commands;
pub mod config;
pub mod desktop;
pub mod errors;
pub mod free;
pub mod i18n;
#[cfg(test)]
mod loop_tests;
pub mod op;
#[cfg(test)]
mod op_tests;
pub mod router;
pub mod safety;
mod small;
mod speech;
pub mod teach;
pub mod tools;
pub mod workflows;

#[derive(Clone, Debug, PartialEq)]
pub enum PillState {
    Idle,
    Listening,
    Thinking { step: String },
    Reply { text: String },
    Approval { question: String },
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PillModel {
    pub state: PillState,
}

impl Default for PillModel {
    fn default() -> Self {
        Self {
            state: PillState::Idle,
        }
    }
}

/// Number of states in the demo cycle.
pub const CYCLE_LEN: usize = 6;

/// Demo state for step `i` (wraps). Texts are long on purpose to prove nothing clips.
pub fn fake_cycle(i: usize) -> PillState {
    match i % CYCLE_LEN {
        0 => PillState::Idle,
        1 => PillState::Listening,
        2 => PillState::Thinking {
            step: "Reading the window list, matching the Save button label and checking the focused control".into(),
        },
        3 => PillState::Reply {
            text: "I opened the Downloads folder and found 14 files from this week. The three largest are installers, about 2 GB together. I can move them to an Archive folder if you want. Nothing was deleted or changed. Tell me which of the files you would like to keep, and I will sort the rest by type and by date so the folder is easier to read later.".into(),
        },
        4 => PillState::Approval {
            question: "Move 3 installer files to the Archive folder?".into(),
        },
        _ => PillState::Settings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_wraps() {
        assert_eq!(fake_cycle(0), fake_cycle(CYCLE_LEN));
    }
}
