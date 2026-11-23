// SPDX-License-Identifier: LicenseRef-Proprietary

pub fn array_at_limit(element: &str, limit: usize) -> Vec<u8> {
    let count = (limit - 1) / (element.len() + 1);
    let mut body = Vec::with_capacity(limit);
    body.push(b'[');
    for index in 0..count {
        if index > 0 {
            body.push(b',');
        }
        body.extend_from_slice(element.as_bytes());
    }
    body.push(b']');
    body.resize(limit, b' ');
    body
}
