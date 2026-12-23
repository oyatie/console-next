// SPDX-License-Identifier: LicenseRef-Proprietary
//! Privacy-request decisions, on the same live snapshot as every other Cedar decision.
use super::DecisionFacts;
use crate::access::NodeRef;
use uuid::Uuid;

impl DecisionFacts {
    /// Own-request reads are independent of HR grants and employee linkage.
    pub fn authorize_privacy_request_read(&self, subject: Uuid) -> Result<bool, String> {
        crate::cedar_pbac::actions::privacy_request_file::read(
            &self.actor.to_string(),
            &self.org.to_string(),
            self.actor == subject,
        )
    }

    /// Privacy self-service uses the same live identity snapshot as other Cedar decisions.
    pub fn authorize_privacy_request(&self, subject: Uuid, is_hr: bool) -> Result<bool, String> {
        crate::cedar_pbac::actions::privacy_request_file::decide(
            &self.actor.to_string(),
            &self.org.to_string(),
            self.actor == subject,
            is_hr,
            self.employee_id.is_some(),
        )
    }

    /// Privacy rights decision and postponement admission: placement permission plus Cedar SoD facts.
    ///
    /// # Errors
    /// A Cedar compilation or evaluation failure.
    pub fn authorize_privacy_request_decide(
        &self,
        node: NodeRef,
        subject: Uuid,
        filed_by: Option<Uuid>,
        original_decided_by: Option<Uuid>,
    ) -> Result<(bool, Vec<String>), String> {
        let holds_permission = self
            .authorize(crate::Feature::PrivacyRequestDecide.as_str(), node)
            .map_err(|e| e.to_string())?;
        crate::cedar_pbac::actions::privacy_request_decide::decide(
            &self.actor.to_string(),
            &self.org.to_string(),
            &self.org.to_string(),
            crate::cedar_pbac::actions::privacy_request_decide::DecisionFacts {
                actor_is_requester: self.actor == subject,
                actor_contributed: filed_by == Some(self.actor),
                actor_holds_permission: holds_permission,
                actor_decided_original: original_decided_by == Some(self.actor),
            },
        )
    }
}
