// SPDX-License-Identifier: LicenseRef-Proprietary
//! OpenAPI contract slice owned directly by `console-hr-rest`.
//!
//! Bodies live as YAML under `openapi/` and are pulled in via `include_str!`.

use console_contracts::{Fragment, NamedYaml, Operation, PathItem};

/// This face's contribution to the composed OpenAPI document.
pub const OPENAPI_FRAGMENT: Fragment = Fragment {
    source: "console-hr-rest",
    paths: PATHS,
    schemas: SCHEMAS,
    parameters: &[],
    responses: &[],
    security_schemes: &[],
    external_schemas: EXTERNAL_SCHEMAS,
};

const EXTERNAL_SCHEMAS: &[&str] = &[
    "ErrorBody",
    "RosterFieldChoice",
    "RosterFieldSection",
    "RosterFieldValueType",
    "Uuid",
];

const PATHS: &[PathItem] = &[
    PathItem {
        path: "/api/v1/employees/{id}/corrections",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__employees__id__corrections.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/employees/{id}/roster-fields",
        operations: &[
            Operation {
                method: "get",
                body: include_str!(
                    "../openapi/paths/api__v1__employees__id__roster-fields.get.yaml"
                ),
            },
            Operation {
                method: "put",
                body: include_str!(
                    "../openapi/paths/api__v1__employees__id__roster-fields.put.yaml"
                ),
            },
        ],
    },
];

const SCHEMAS: &[NamedYaml] = &[
    NamedYaml {
        name: "BulkLifecycleBatchPage",
        body: include_str!("../openapi/schemas/BulkLifecycleBatchPage.yaml"),
    },
    NamedYaml {
        name: "BulkLifecycleBatchSummary",
        body: include_str!("../openapi/schemas/BulkLifecycleBatchSummary.yaml"),
    },
    NamedYaml {
        name: "EmployeeCorrectionItem",
        body: include_str!("../openapi/schemas/EmployeeCorrectionItem.yaml"),
    },
    NamedYaml {
        name: "EmployeeCorrectionPage",
        body: include_str!("../openapi/schemas/EmployeeCorrectionPage.yaml"),
    },
    NamedYaml {
        name: "EmployeeRosterFieldValue",
        body: include_str!("../openapi/schemas/EmployeeRosterFieldValue.yaml"),
    },
    NamedYaml {
        name: "EmployeeRosterFieldValuesResponse",
        body: include_str!("../openapi/schemas/EmployeeRosterFieldValuesResponse.yaml"),
    },
    NamedYaml {
        name: "PutEmployeeRosterFieldValue",
        body: include_str!("../openapi/schemas/PutEmployeeRosterFieldValue.yaml"),
    },
    NamedYaml {
        name: "PutEmployeeRosterFieldsRequest",
        body: include_str!("../openapi/schemas/PutEmployeeRosterFieldsRequest.yaml"),
    },
];
