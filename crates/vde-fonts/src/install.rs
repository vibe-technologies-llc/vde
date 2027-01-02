use vde_faces::{CandidateStatus, ConflictChoice, InstallPlan};

use crate::preview::Previews;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InstallScope {
    #[default]
    OnlyMe,
    Everyone,
}

#[derive(Clone, Debug)]
pub struct InstallDialog {
    pub plan: InstallPlan,
    pub ticked: Vec<bool>,
    pub choices: Vec<ConflictChoice>,
    pub scope: InstallScope,
    pub previews: Previews,
    pub is_installing: bool,
}

impl InstallDialog {
    pub fn from_plan(plan: InstallPlan) -> Self {
        let ticked = plan
            .candidates
            .iter()
            .map(|candidate| {
                matches!(
                    candidate.status,
                    CandidateStatus::New { .. }
                        | CandidateStatus::AlreadyInstalledOtherVersion { .. }
                )
            })
            .collect();
        let choices = plan
            .candidates
            .iter()
            .map(|candidate| match &candidate.status {
                CandidateStatus::AlreadyInstalledOtherVersion { .. } => ConflictChoice::Replace,
                CandidateStatus::AlreadyInstalledSameVersion { .. }
                | CandidateStatus::New { .. }
                | CandidateStatus::Broken { .. } => ConflictChoice::Skip,
            })
            .collect();

        Self {
            plan,
            ticked,
            choices,
            scope: InstallScope::OnlyMe,
            previews: Previews::default(),
            is_installing: false,
        }
    }

    #[must_use]
    pub fn showing(mut self, previews: Previews) -> Self {
        self.previews = previews;
        self
    }

    pub fn is_ticked(&self, index: usize) -> bool {
        let Some(candidate) = self.plan.candidates.get(index) else {
            return false;
        };

        match &candidate.status {
            CandidateStatus::New { .. } => self.ticked.get(index).copied().unwrap_or(true),

            CandidateStatus::AlreadyInstalledSameVersion { .. }
            | CandidateStatus::AlreadyInstalledOtherVersion { .. } => !matches!(
                self.choices.get(index).copied(),
                None | Some(ConflictChoice::Skip)
            ),

            CandidateStatus::Broken { .. } => false,
        }
    }

    pub fn toggle_candidate(&mut self, index: usize) {
        let Some(candidate) = self.plan.candidates.get(index) else {
            return;
        };

        match &candidate.status {
            CandidateStatus::New { .. } => {
                if let Some(slot) = self.ticked.get_mut(index) {
                    *slot = !*slot;
                }
            }

            CandidateStatus::AlreadyInstalledSameVersion { .. }
            | CandidateStatus::AlreadyInstalledOtherVersion { .. } => {
                if let Some(choice) = self.choices.get_mut(index) {
                    if *choice == ConflictChoice::Skip {
                        *choice = ConflictChoice::Replace;

                        if let Some(slot) = self.ticked.get_mut(index) {
                            *slot = true;
                        }
                    } else {
                        *choice = ConflictChoice::Skip;

                        if let Some(slot) = self.ticked.get_mut(index) {
                            *slot = false;
                        }
                    }
                }
            }

            CandidateStatus::Broken { .. } => {}
        }
    }

    pub fn set_choice(&mut self, index: usize, choice: ConflictChoice) {
        if let Some(slot) = self.choices.get_mut(index) {
            *slot = choice;
        }

        if let Some(slot) = self.ticked.get_mut(index) {
            *slot = choice != ConflictChoice::Skip;
        }
    }

    pub fn install_count(&self) -> usize {
        (0..self.plan.candidates.len())
            .filter(|index| self.is_ticked(*index))
            .count()
    }

    pub fn filtered_for_install(&self) -> (InstallPlan, Vec<ConflictChoice>) {
        let mut candidates = Vec::with_capacity(self.plan.candidates.len());
        let mut choices = Vec::with_capacity(self.choices.len());

        for (index, candidate) in self.plan.candidates.iter().enumerate() {
            if matches!(candidate.status, CandidateStatus::New { .. }) && !self.is_ticked(index) {
                continue;
            }

            candidates.push(candidate.clone());
            choices.push(
                self.choices
                    .get(index)
                    .copied()
                    .unwrap_or(ConflictChoice::Skip),
            );
        }

        (
            InstallPlan {
                source_name: self.plan.source_name.clone(),
                candidates,
            },
            choices,
        )
    }
}
