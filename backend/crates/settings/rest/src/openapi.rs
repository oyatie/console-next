//! This face's slice of the published OpenAPI contract.
//!
//! Bodies live as YAML under `openapi/` and are pulled in via `include_str!`.
//! `console_contracts` re-indents them; composition rejects duplicate keys.

use console_contracts::{Fragment, NamedYaml, Operation, PathItem};

/// This face's contribution to the composed OpenAPI document.
pub const OPENAPI_FRAGMENT: Fragment = Fragment {
    source: "console-settings-rest",
    paths: PATHS,
    schemas: SCHEMAS,
    parameters: &[],
    responses: &[],
    security_schemes: &[],
    external_schemas: EXTERNAL_SCHEMAS,
};

const EXTERNAL_SCHEMAS: &[&str] = &[
    "ActorKind",
    "ErrorBody",
    "MobilePasskeyStepUpEnvelope",
    "Timestamp",
    "Uuid",
];

const PATHS: &[PathItem] = &[
    PathItem {
        path: "/api/v1/approval-delegations",
        operations: &[
            Operation {
                method: "get",
                body: include_str!("../openapi/paths/api__v1__approval-delegations.get.yaml"),
            },
            Operation {
                method: "post",
                body: include_str!("../openapi/paths/api__v1__approval-delegations.post.yaml"),
            },
        ],
    },
    PathItem {
        path: "/api/v1/approval-delegations/{id}/revoke",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__approval-delegations__id__revoke.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/approval-policies",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__approval-policies.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/approval-policies/{doc_class}",
        operations: &[Operation {
            method: "put",
            body: include_str!("../openapi/paths/api__v1__approval-policies__doc_class.put.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/reason-codes",
        operations: &[
            Operation {
                method: "get",
                body: include_str!("../openapi/paths/api__v1__reason-codes.get.yaml"),
            },
            Operation {
                method: "post",
                body: include_str!("../openapi/paths/api__v1__reason-codes.post.yaml"),
            },
        ],
    },
    PathItem {
        path: "/api/v1/reason-codes/stats",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__reason-codes__stats.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/reason-codes/{domain}/{code}",
        operations: &[Operation {
            method: "patch",
            body: include_str!("../openapi/paths/api__v1__reason-codes__domain__code.patch.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/settings",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__settings.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/settings/overtime-attestations",
        operations: &[
            Operation {
                method: "get",
                body: include_str!(
                    "../openapi/paths/api__v1__settings__overtime-attestations.get.yaml"
                ),
            },
            Operation {
                method: "post",
                body: include_str!(
                    "../openapi/paths/api__v1__settings__overtime-attestations.post.yaml"
                ),
            },
        ],
    },
    PathItem {
        path: "/api/v1/settings/{key}",
        operations: &[Operation {
            method: "post",
            body: include_str!("../openapi/paths/api__v1__settings__key.post.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/settings/{key}/history",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__settings__key__history.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/settings/{key}/planned/{id}/cancel",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__settings__key__planned__id__cancel.post.yaml"
            ),
        }],
    },
];

const SCHEMAS: &[NamedYaml] = &[
    NamedYaml {
        name: "ApprovalDelegation",
        body: include_str!("../openapi/schemas/ApprovalDelegation.yaml"),
    },
    NamedYaml {
        name: "ApprovalDocClass",
        body: include_str!("../openapi/schemas/ApprovalDocClass.yaml"),
    },
    NamedYaml {
        name: "ApprovalDueMode",
        body: include_str!("../openapi/schemas/ApprovalDueMode.yaml"),
    },
    NamedYaml {
        name: "ApprovalPolicy",
        body: include_str!("../openapi/schemas/ApprovalPolicy.yaml"),
    },
    NamedYaml {
        name: "ApprovalPolicyStep",
        body: include_str!("../openapi/schemas/ApprovalPolicyStep.yaml"),
    },
    NamedYaml {
        name: "ApprovalPolicyStepInput",
        body: include_str!("../openapi/schemas/ApprovalPolicyStepInput.yaml"),
    },
    NamedYaml {
        name: "ApprovalResolverKind",
        body: include_str!("../openapi/schemas/ApprovalResolverKind.yaml"),
    },
    NamedYaml {
        name: "ApprovalStepKind",
        body: include_str!("../openapi/schemas/ApprovalStepKind.yaml"),
    },
    NamedYaml {
        name: "CoHeadRule",
        body: include_str!("../openapi/schemas/CoHeadRule.yaml"),
    },
    NamedYaml {
        name: "CreateApprovalDelegationRequest",
        body: include_str!("../openapi/schemas/CreateApprovalDelegationRequest.yaml"),
    },
    NamedYaml {
        name: "CreateOvertimeAttestationRequest",
        body: include_str!("../openapi/schemas/CreateOvertimeAttestationRequest.yaml"),
    },
    NamedYaml {
        name: "OvertimeRuleAttestation",
        body: include_str!("../openapi/schemas/OvertimeRuleAttestation.yaml"),
    },
    NamedYaml {
        name: "ReasonCatalogEntry",
        body: include_str!("../openapi/schemas/ReasonCatalogEntry.yaml"),
    },
    NamedYaml {
        name: "ReasonCode",
        body: include_str!("../openapi/schemas/ReasonCode.yaml"),
    },
    NamedYaml {
        name: "ReasonCodeAddRequest",
        body: include_str!("../openapi/schemas/ReasonCodeAddRequest.yaml"),
    },
    NamedYaml {
        name: "ReasonCodeSourceStats",
        body: include_str!("../openapi/schemas/ReasonCodeSourceStats.yaml"),
    },
    NamedYaml {
        name: "ReasonCodeUpdateRequest",
        body: include_str!("../openapi/schemas/ReasonCodeUpdateRequest.yaml"),
    },
    NamedYaml {
        name: "SaveApprovalPolicyRequest",
        body: include_str!("../openapi/schemas/SaveApprovalPolicyRequest.yaml"),
    },
    NamedYaml {
        name: "SettingChange",
        body: include_str!("../openapi/schemas/SettingChange.yaml"),
    },
    NamedYaml {
        name: "SettingChangePlan",
        body: include_str!("../openapi/schemas/SettingChangePlan.yaml"),
    },
    NamedYaml {
        name: "SettingChangeRequest",
        body: include_str!("../openapi/schemas/SettingChangeRequest.yaml"),
    },
    NamedYaml {
        name: "SettingDirection",
        body: include_str!("../openapi/schemas/SettingDirection.yaml"),
    },
    NamedYaml {
        name: "SettingEntry",
        body: include_str!("../openapi/schemas/SettingEntry.yaml"),
    },
    NamedYaml {
        name: "SettingOverrideRecord",
        body: include_str!("../openapi/schemas/SettingOverrideRecord.yaml"),
    },
    NamedYaml {
        name: "SettingValue",
        body: include_str!("../openapi/schemas/SettingValue.yaml"),
    },
    NamedYaml {
        name: "SettingVersionId",
        body: include_str!("../openapi/schemas/SettingVersionId.yaml"),
    },
    NamedYaml {
        name: "TenantReasonCode",
        body: include_str!("../openapi/schemas/TenantReasonCode.yaml"),
    },
];
