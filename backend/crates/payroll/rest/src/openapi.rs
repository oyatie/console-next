//! This face's slice of the published OpenAPI contract.
//!
//! Bodies live as YAML under `openapi/` and are pulled in via `include_str!`.
//! `console_contracts` re-indents them; composition rejects duplicate keys.

use console_contracts::{Fragment, NamedYaml, Operation, PathItem};

/// This face's contribution to the composed OpenAPI document.
pub const OPENAPI_FRAGMENT: Fragment = Fragment {
    source: "console-payroll-rest",
    paths: PATHS,
    schemas: SCHEMAS,
    parameters: &[],
    responses: &[],
    security_schemes: &[],
    external_schemas: EXTERNAL_SCHEMAS,
};

const EXTERNAL_SCHEMAS: &[&str] = &["PasskeyStepUpAssertion", "Timestamp", "Uuid"];

const PATHS: &[PathItem] = &[
    PathItem {
        path: "/api/v1/payroll/employees/{employeeId}/contract-wages",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__employees__employeeId__contract-wages.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/employees/{employeeId}/payslip-draft",
        operations: &[Operation {
            method: "get",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__employees__employeeId__payslip-draft.get.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/pay-group-memberships",
        operations: &[
            Operation {
                method: "get",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__pay-group-memberships.get.yaml"
                ),
            },
            Operation {
                method: "post",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__pay-group-memberships.post.yaml"
                ),
            },
        ],
    },
    PathItem {
        path: "/api/v1/payroll/pay-groups",
        operations: &[
            Operation {
                method: "get",
                body: include_str!("../openapi/paths/api__v1__payroll__pay-groups.get.yaml"),
            },
            Operation {
                method: "post",
                body: include_str!("../openapi/paths/api__v1__payroll__pay-groups.post.yaml"),
            },
        ],
    },
    PathItem {
        path: "/api/v1/payroll/payslips/me",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__payroll__payslips__me.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/payslips/me/annual",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__payroll__payslips__me__annual.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/reference/rates",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__payroll__reference__rates.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs",
        operations: &[
            Operation {
                method: "get",
                body: include_str!("../openapi/paths/api__v1__payroll__runs.get.yaml"),
            },
            Operation {
                method: "post",
                body: include_str!("../openapi/paths/api__v1__payroll__runs.post.yaml"),
            },
        ],
    },
    PathItem {
        path: "/api/v1/payroll/runs/preview",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__preview.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__id.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/bank-transfer-export",
        operations: &[Operation {
            method: "get",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__bank-transfer-export.get.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/calculate",
        operations: &[Operation {
            method: "post",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__id__calculate.post.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/close-attendance",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__close-attendance.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/close-preflight",
        operations: &[Operation {
            method: "get",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__close-preflight.get.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/decision",
        operations: &[Operation {
            method: "post",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__id__decision.post.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/disbursement/attest",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__disbursement__attest.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/exceptions",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__id__exceptions.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/exceptions/resolve",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__exceptions__resolve.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/exceptions/{exceptionId}/resolve",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__exceptions__exceptionId__resolve.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/first-month-pension",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__first-month-pension.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/issue-payslips",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__issue-payslips.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/payslip-delivery",
        operations: &[Operation {
            method: "get",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__payslip-delivery.get.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/professional-validation",
        operations: &[
            Operation {
                method: "get",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__runs__id__professional-validation.get.yaml"
                ),
            },
            Operation {
                method: "post",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__runs__id__professional-validation.post.yaml"
                ),
            },
        ],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/provisional-settlement",
        operations: &[Operation {
            method: "get",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__provisional-settlement.get.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/retro-adjustments",
        operations: &[
            Operation {
                method: "get",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__runs__id__retro-adjustments.get.yaml"
                ),
            },
            Operation {
                method: "post",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__runs__id__retro-adjustments.post.yaml"
                ),
            },
        ],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/schedule-disbursement",
        operations: &[Operation {
            method: "post",
            body: include_str!(
                "../openapi/paths/api__v1__payroll__runs__id__schedule-disbursement.post.yaml"
            ),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/submit",
        operations: &[Operation {
            method: "post",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__id__submit.post.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/wage-ledger",
        operations: &[Operation {
            method: "get",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__id__wage-ledger.get.yaml"),
        }],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/wage-sources",
        operations: &[
            Operation {
                method: "get",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__runs__id__wage-sources.get.yaml"
                ),
            },
            Operation {
                method: "post",
                body: include_str!(
                    "../openapi/paths/api__v1__payroll__runs__id__wage-sources.post.yaml"
                ),
            },
        ],
    },
    PathItem {
        path: "/api/v1/payroll/runs/{id}/withdraw",
        operations: &[Operation {
            method: "post",
            body: include_str!("../openapi/paths/api__v1__payroll__runs__id__withdraw.post.yaml"),
        }],
    },
];

const SCHEMAS: &[NamedYaml] = &[
    NamedYaml {
        name: "AttestPayrollDisbursementRequest",
        body: include_str!("../openapi/schemas/AttestPayrollDisbursementRequest.yaml"),
    },
    NamedYaml {
        name: "ClosePayrollAttendanceRequest",
        body: include_str!("../openapi/schemas/ClosePayrollAttendanceRequest.yaml"),
    },
    NamedYaml {
        name: "CreatePayGroup",
        body: include_str!("../openapi/schemas/CreatePayGroup.yaml"),
    },
    NamedYaml {
        name: "CreatePayrollRetroAdjustmentRequest",
        body: include_str!("../openapi/schemas/CreatePayrollRetroAdjustmentRequest.yaml"),
    },
    NamedYaml {
        name: "CreatePayrollRun",
        body: include_str!("../openapi/schemas/CreatePayrollRun.yaml"),
    },
    NamedYaml {
        name: "DecidePayrollRunRequest",
        body: include_str!("../openapi/schemas/DecidePayrollRunRequest.yaml"),
    },
    NamedYaml {
        name: "IssuedWithholdingAmounts",
        body: include_str!("../openapi/schemas/IssuedWithholdingAmounts.yaml"),
    },
    NamedYaml {
        name: "MyPayrollLine",
        body: include_str!("../openapi/schemas/MyPayrollLine.yaml"),
    },
    NamedYaml {
        name: "MyPayrollLinePage",
        body: include_str!("../openapi/schemas/MyPayrollLinePage.yaml"),
    },
    NamedYaml {
        name: "PayGroup",
        body: include_str!("../openapi/schemas/PayGroup.yaml"),
    },
    NamedYaml {
        name: "PayGroupDefinition",
        body: include_str!("../openapi/schemas/PayGroupDefinition.yaml"),
    },
    NamedYaml {
        name: "PayGroupPage",
        body: include_str!("../openapi/schemas/PayGroupPage.yaml"),
    },
    NamedYaml {
        name: "PayGroupPayBases",
        body: include_str!("../openapi/schemas/PayGroupPayBases.yaml"),
    },
    NamedYaml {
        name: "PayGroupPeriodRule",
        body: include_str!("../openapi/schemas/PayGroupPeriodRule.yaml"),
    },
    NamedYaml {
        name: "PayGroupRules",
        body: include_str!("../openapi/schemas/PayGroupRules.yaml"),
    },
    NamedYaml {
        name: "PayrollBankTransferBatch",
        body: include_str!("../openapi/schemas/PayrollBankTransferBatch.yaml"),
    },
    NamedYaml {
        name: "PayrollBankTransferExclusion",
        body: include_str!("../openapi/schemas/PayrollBankTransferExclusion.yaml"),
    },
    NamedYaml {
        name: "PayrollBankTransferItem",
        body: include_str!("../openapi/schemas/PayrollBankTransferItem.yaml"),
    },
    NamedYaml {
        name: "PayrollBankTransferSummary",
        body: include_str!("../openapi/schemas/PayrollBankTransferSummary.yaml"),
    },
    NamedYaml {
        name: "PayrollCalculationDeduction",
        body: include_str!("../openapi/schemas/PayrollCalculationDeduction.yaml"),
    },
    NamedYaml {
        name: "PayrollClosePreflight",
        body: include_str!("../openapi/schemas/PayrollClosePreflight.yaml"),
    },
    NamedYaml {
        name: "PayrollDisbursement",
        body: include_str!("../openapi/schemas/PayrollDisbursement.yaml"),
    },
    NamedYaml {
        name: "PayrollEmployeeProvisionalSettlement",
        body: include_str!("../openapi/schemas/PayrollEmployeeProvisionalSettlement.yaml"),
    },
    NamedYaml {
        name: "PayrollException",
        body: include_str!("../openapi/schemas/PayrollException.yaml"),
    },
    NamedYaml {
        name: "PayrollExceptionPage",
        body: include_str!("../openapi/schemas/PayrollExceptionPage.yaml"),
    },
    NamedYaml {
        name: "PayrollLineSummary",
        body: include_str!("../openapi/schemas/PayrollLineSummary.yaml"),
    },
    NamedYaml {
        name: "PayrollLinesCalcSummary",
        body: include_str!("../openapi/schemas/PayrollLinesCalcSummary.yaml"),
    },
    NamedYaml {
        name: "PayrollLinkedRef",
        body: include_str!("../openapi/schemas/PayrollLinkedRef.yaml"),
    },
    NamedYaml {
        name: "PayrollPayslipDeliveryItem",
        body: include_str!("../openapi/schemas/PayrollPayslipDeliveryItem.yaml"),
    },
    NamedYaml {
        name: "PayrollPayslipDeliverySummary",
        body: include_str!("../openapi/schemas/PayrollPayslipDeliverySummary.yaml"),
    },
    NamedYaml {
        name: "PayrollPayslipDraft",
        body: include_str!("../openapi/schemas/PayrollPayslipDraft.yaml"),
    },
    NamedYaml {
        name: "PayrollPayslipDraftDeduction",
        body: include_str!("../openapi/schemas/PayrollPayslipDraftDeduction.yaml"),
    },
    NamedYaml {
        name: "PayrollPreflightCheck",
        body: include_str!("../openapi/schemas/PayrollPreflightCheck.yaml"),
    },
    NamedYaml {
        name: "PayrollProfessionalGate",
        body: include_str!("../openapi/schemas/PayrollProfessionalGate.yaml"),
    },
    NamedYaml {
        name: "PayrollProfessionalReview",
        body: include_str!("../openapi/schemas/PayrollProfessionalReview.yaml"),
    },
    NamedYaml {
        name: "PayrollProfessionalReviewCommand",
        body: include_str!("../openapi/schemas/PayrollProfessionalReviewCommand.yaml"),
    },
    NamedYaml {
        name: "PayrollProvisionalLineDifference",
        body: include_str!("../openapi/schemas/PayrollProvisionalLineDifference.yaml"),
    },
    NamedYaml {
        name: "PayrollProvisionalSettlementReport",
        body: include_str!("../openapi/schemas/PayrollProvisionalSettlementReport.yaml"),
    },
    NamedYaml {
        name: "PayrollRate",
        body: include_str!("../openapi/schemas/PayrollRate.yaml"),
    },
    NamedYaml {
        name: "PayrollRates",
        body: include_str!("../openapi/schemas/PayrollRates.yaml"),
    },
    NamedYaml {
        name: "PayrollRetroAdjustment",
        body: include_str!("../openapi/schemas/PayrollRetroAdjustment.yaml"),
    },
    NamedYaml {
        name: "PayrollRetroAdjustmentList",
        body: include_str!("../openapi/schemas/PayrollRetroAdjustmentList.yaml"),
    },
    NamedYaml {
        name: "PayrollRunCalcSummary",
        body: include_str!("../openapi/schemas/PayrollRunCalcSummary.yaml"),
    },
    NamedYaml {
        name: "PayrollRunDetail",
        body: include_str!("../openapi/schemas/PayrollRunDetail.yaml"),
    },
    NamedYaml {
        name: "PayrollRunKind",
        body: include_str!("../openapi/schemas/PayrollRunKind.yaml"),
    },
    NamedYaml {
        name: "PayrollRunPage",
        body: include_str!("../openapi/schemas/PayrollRunPage.yaml"),
    },
    NamedYaml {
        name: "PayrollRunPreview",
        body: include_str!("../openapi/schemas/PayrollRunPreview.yaml"),
    },
    NamedYaml {
        name: "PayrollRunSummary",
        body: include_str!("../openapi/schemas/PayrollRunSummary.yaml"),
    },
    NamedYaml {
        name: "PayrollStatutoryCitation",
        body: include_str!("../openapi/schemas/PayrollStatutoryCitation.yaml"),
    },
    NamedYaml {
        name: "PayrollStatutoryInstrument",
        body: include_str!("../openapi/schemas/PayrollStatutoryInstrument.yaml"),
    },
    NamedYaml {
        name: "PayrollEmployerInsuranceInput",
        body: include_str!("../openapi/schemas/PayrollEmployerInsuranceInput.yaml"),
    },
    NamedYaml {
        name: "PayrollEmployerContributions",
        body: include_str!("../openapi/schemas/PayrollEmployerContributions.yaml"),
    },
    NamedYaml {
        name: "PayrollEmployerPremium",
        body: include_str!("../openapi/schemas/PayrollEmployerPremium.yaml"),
    },
    NamedYaml {
        name: "PayrollUnlinkedPayslipRecipient",
        body: include_str!("../openapi/schemas/PayrollUnlinkedPayslipRecipient.yaml"),
    },
    NamedYaml {
        name: "PayrollWageLedgerReport",
        body: include_str!("../openapi/schemas/PayrollWageLedgerReport.yaml"),
    },
    NamedYaml {
        name: "PayrollWageLedgerRow",
        body: include_str!("../openapi/schemas/PayrollWageLedgerRow.yaml"),
    },
    NamedYaml {
        name: "PayrollWageSourceInput",
        body: include_str!("../openapi/schemas/PayrollWageSourceInput.yaml"),
    },
    NamedYaml {
        name: "ResolvePayrollExceptionRequest",
        body: include_str!("../openapi/schemas/ResolvePayrollExceptionRequest.yaml"),
    },
    NamedYaml {
        name: "ResolvePayrollExceptionsRequest",
        body: include_str!("../openapi/schemas/ResolvePayrollExceptionsRequest.yaml"),
    },
    NamedYaml {
        name: "SchedulePayrollDisbursementRequest",
        body: include_str!("../openapi/schemas/SchedulePayrollDisbursementRequest.yaml"),
    },
];
