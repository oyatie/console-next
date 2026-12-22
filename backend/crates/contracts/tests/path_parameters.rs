// SPDX-License-Identifier: LicenseRef-Proprietary
//! A path item's shared parameter list composes ahead of its operations.

use console_contracts::{Fragment, Operation, PathItem, compose};

#[test]
fn shared_path_parameters_precede_the_operations() -> Result<(), Box<dyn std::error::Error>> {
    const ITEM: Fragment = Fragment {
        source: "console-demo-items-rest",
        paths: &[PathItem {
            path: "/api/v1/items/{id}",
            operations: &[
                Operation {
                    method: "get",
                    body: "operationId: readItem\nresponses:\n  '200':\n    description: ok\n",
                },
                Operation {
                    method: "parameters",
                    body: "# SPDX-License-Identifier: LicenseRef-Proprietary\n- name: id\n  in: path\n  required: true\n",
                },
            ],
        }],
        schemas: &[],
        external_schemas: &[],
        parameters: &[],
        responses: &[],
        security_schemes: &[],
    };
    assert_eq!(
        compose(&[&ITEM])?,
        concat!(
            "paths:\n",
            "  /api/v1/items/{id}:\n",
            "    parameters:\n",
            "    # SPDX-License-Identifier: LicenseRef-Proprietary\n",
            "    - name: id\n",
            "      in: path\n",
            "      required: true\n",
            "    get:\n",
            "      operationId: readItem\n",
            "      responses:\n",
            "        '200':\n",
            "          description: ok\n",
        )
    );
    Ok(())
}
