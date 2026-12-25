//! "Watch me, then repeat" in the pill. The recorder and the replay live in `glint_core::teach`.
use crate::runner::Job;
use crate::strings::sf;
use crate::{Pill, View, config, show_pill};
use eframe::egui;
use glint_core::errors::GlintError;
use glint_core::safety::is_stop_phrase;
use glint_core::teach::{self, Phrase, Recorder, Step};
use glint_core::workflows::{Store, Workflow, WorkflowCmd};
use glint_win::observe::Observer;

#[derive(Default)]
pub struct Watch {
    /// Set only while recording. Dropping it removes the hooks.
    live: Option<(Observer, Recorder)>,
    /// Watched steps that have no name yet.
    pending: Option<Vec<Step>>,
    /// Name and list item of the last run, for "repeat for the next item".
    last: Option<(String, usize)>,
}

impl Watch {
    /// Number of steps so far. None when not watching.
    pub fn watching(&self) -> Option<usize> {
        self.live.as_ref().map(|(_, r)| r.len())
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
}

fn store() -> Store {
    Store::new(&config::data_dir().join("workflows"))
}

impl Pill {
    fn watch_reply(&mut self, text: impl Into<String>, can_save: bool) {
        self.view = View::Reply {
            text: text.into(),
            code: String::new(),
            need_settings: false,
            can_save,
        };
    }

    /// True when the line was for watch mode.
    pub(crate) fn watch_line(&mut self, ctx: &egui::Context, line: &str) -> bool {
        let phrase = teach::parse(line);
        if self.watch.live.is_some() {
            if phrase == Some(Phrase::Stop) || is_stop_phrase(line) {
                self.watch_end();
            }
            // nothing else runs while watching
            return true;
        }
        match phrase {
            Some(Phrase::Start) => self.watch_start(),
            Some(Phrase::Save(name)) if self.watch.pending.is_some() => self.watch_save(&name),
            Some(Phrase::Next) => match self.watch.last.clone() {
                Some((name, item)) => {
                    self.run(ctx, Job::Workflow(WorkflowCmd::Next(name, item + 1), None));
                }
                None => self.show_error("Run saved steps first, then ask for the next item."),
            },
            _ => return false,
        }
        true
    }

    fn watch_start(&mut self) {
        if self.job.is_some() || self.live.is_some() {
            self.show_error("Stop the running task first.");
            return;
        }
        match Observer::start() {
            Ok(o) => {
                self.watch.live = Some((o, Recorder::default()));
                self.watch.pending = None;
                self.view = View::Idle;
                show_pill(false);
            }
            Err(e) => self.show_error(e.message()),
        }
    }

    pub(crate) fn watch_poll(&mut self) {
        if let Some((o, r)) = &mut self.watch.live {
            o.drain().into_iter().for_each(|e| r.push(e));
        }
    }

    pub(crate) fn watch_end(&mut self) {
        self.watch_poll();
        let Some((_, r)) = self.watch.live.take() else {
            return;
        };
        if r.is_empty() {
            self.show_error("I saw no steps. Nothing was saved.");
            return;
        }
        let steps = r.finish();
        let n = steps.len().to_string();
        let text = sf(&self.lang(), "watch_saw", &[("n", &n)]);
        self.watch.pending = Some(steps);
        self.watch_reply(text, true);
    }

    pub(crate) fn watch_save(&mut self, name: &str) {
        let Some(taught) = self.watch.pending.clone() else {
            return;
        };
        let w = Workflow {
            name: name.to_string(),
            steps: taught.iter().map(Step::describe).collect(),
            taught,
        };
        match store().save(&w) {
            Ok(()) => {
                self.watch.pending = None;
                let text = sf(&self.lang(), "saved_wf", &[("name", name)]);
                self.watch_reply(text, false);
            }
            Err(e) => self.show_error(GlintError::new("GL-WFL-009", e.to_string())),
        }
    }

    /// Remember the last run, for "repeat for the next item".
    pub(crate) fn watch_ran(&mut self, job: &Job) {
        if self.job.is_some() {
            return;
        }
        match job {
            Job::Workflow(WorkflowCmd::Run(name), _) => self.watch.last = Some((name.clone(), 0)),
            // shortcut: a failed "next" still counts its item; "run workflow" starts over
            Job::Workflow(WorkflowCmd::Next(name, item), _) => {
                self.watch.last = Some((name.clone(), *item));
            }
            _ => {}
        }
    }
}
