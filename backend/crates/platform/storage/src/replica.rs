// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{
    CONTENT_LENGTH, CopyObjectRequest, HeaderMap, HeaderName, HeaderValue, Method, ObjectHead,
    Rfc3339, SeaweedS3Storage, StorageError, Timestamp, ensure_success, header_i64, header_string,
    header_value, s3_response_error, sigv4,
};

impl SeaweedS3Storage {
    pub async fn head_object_version(
        &self,
        bucket: &str,
        key: &str,
        version_id: &str,
    ) -> Result<ObjectHead, StorageError> {
        let mut headers = HeaderMap::new();
        headers.insert("x-amz-checksum-mode", HeaderValue::from_static("ENABLED"));
        let response = self
            .s3(
                Method::HEAD,
                self.object_version_url(bucket, key, version_id)?,
                headers,
                Vec::new(),
            )
            .await?;
        if !response.status().is_success() {
            return Err(s3_response_error("head object version", response).await);
        }
        let headers = response.headers();
        Ok(ObjectHead {
            size_bytes: header_i64(headers, &CONTENT_LENGTH).unwrap_or_default(),
            e_tag: header_string(headers, "etag"),
            checksum_sha256: header_string(headers, "x-amz-checksum-sha256"),
            object_lock_mode: header_string(headers, "x-amz-object-lock-mode"),
            retain_until: header_string(headers, "x-amz-object-lock-retain-until-date"),
        })
    }

    pub async fn put_compliance_retention(
        &self,
        bucket: &str,
        key: &str,
        retain_until: Timestamp,
    ) -> Result<(), StorageError> {
        self.put_retention_at(
            self.object_subresource_url(bucket, key, "retention")?,
            retain_until,
        )
        .await
    }

    async fn put_retention_at(
        &self,
        url: url::Url,
        retain_until: Timestamp,
    ) -> Result<(), StorageError> {
        let retain_until = retain_until
            .format(&Rfc3339)
            .map_err(|err| StorageError::S3(format!("invalid retain-until timestamp: {err}")))?;
        let response = self
            .s3(
                Method::PUT,
                url,
                sigv4::content_type("application/xml")?,
                format!("<Retention><Mode>COMPLIANCE</Mode><RetainUntilDate>{retain_until}</RetainUntilDate></Retention>").into(),
            )
            .await?;
        ensure_success("put object retention", response).await
    }

    pub(super) async fn copy_replica(
        &self,
        request: CopyObjectRequest,
    ) -> Result<(), StorageError> {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-amz-copy-source"),
            header_value(&format!(
                "/{}/{}",
                request.source_bucket, request.source_key
            ))?,
        );
        if let Some(retain_until) = request.retain_until {
            headers.insert(
                HeaderName::from_static("x-amz-object-lock-mode"),
                HeaderValue::from_static("COMPLIANCE"),
            );
            headers.insert(
                HeaderName::from_static("x-amz-object-lock-retain-until-date"),
                header_value(&retain_until.format(&Rfc3339).map_err(|err| {
                    StorageError::S3(format!("invalid retain-until timestamp: {err}"))
                })?)?,
            );
        }
        let mut url = self.object_url(&request.destination_bucket, &request.destination_key)?;
        let response = self
            .s3(Method::PUT, url.clone(), headers, Vec::new())
            .await?;
        if !response.status().is_success() {
            return Err(s3_response_error("copy object", response).await);
        }
        if let Some(retain_until) = request.retain_until {
            // Bind retention to this copy even if another attempt writes the same key.
            let version = header_string(response.headers(), "x-amz-version-id")
                .filter(|id| !id.is_empty() && id != "null")
                .ok_or_else(|| StorageError::S3("retained copy has no version ID".into()))?;
            url.query_pairs_mut()
                .append_pair("retention", "")
                .append_pair("versionId", &version);
            self.put_retention_at(url, retain_until).await?;
        }
        Ok(())
    }
}

/// A retained, version-specific S3 receipt. Construction requires the store to
/// confirm the uploaded checksum, length, lock mode and retention deadline.
#[derive(Debug)]
pub struct RetainedVersion {
    pub key: String,
    pub version_id: String,
    pub retain_until: Timestamp,
}

impl SeaweedS3Storage {
    pub async fn put_retained_document(
        &self,
        bucket: &str,
        key: &str,
        bytes: Vec<u8>,
        checksum_base64: &str,
        retain_until: Timestamp,
    ) -> Result<RetainedVersion, StorageError> {
        let size = bytes.len();
        let object = self.object_url(bucket, key)?;
        let mut headers = sigv4::content_type("application/octet-stream")?;
        headers.insert("if-none-match", HeaderValue::from_static("*"));
        headers.insert("x-amz-checksum-sha256", header_value(checksum_base64)?);
        headers.insert(
            "x-amz-object-lock-mode",
            HeaderValue::from_static("COMPLIANCE"),
        );
        let date = retain_until
            .format(&Rfc3339)
            .map_err(|_| StorageError::Verification("invalid document retention date".into()))?;
        headers.insert("x-amz-object-lock-retain-until-date", header_value(&date)?);
        let put = self.s3(Method::PUT, object.clone(), headers, bytes).await?;
        let version = if put.status().is_success() {
            header_string(put.headers(), "x-amz-version-id")
        } else if put.status() == reqwest::StatusCode::PRECONDITION_FAILED {
            let current = self.s3_empty(Method::HEAD, object).await?;
            if !current.status().is_success() {
                return Err(s3_response_error("inspect retained document", current).await);
            }
            header_string(current.headers(), "x-amz-version-id")
        } else {
            return Err(s3_response_error("store retained document", put).await);
        };
        let version = version
            .filter(|v| !v.is_empty() && v != "null")
            .ok_or_else(|| {
                StorageError::Verification("versioned object lock is required".into())
            })?;
        let mut headers = HeaderMap::new();
        headers.insert("x-amz-checksum-mode", HeaderValue::from_static("ENABLED"));
        let url = self.object_version_url(bucket, key, &version)?;
        let head = self.s3(Method::HEAD, url, headers, Vec::new()).await?;
        if !head.status().is_success() {
            return Err(s3_response_error("verify retained document version", head).await);
        }
        let headers = head.headers();
        let actual_until = header_string(headers, "x-amz-object-lock-retain-until-date")
            .and_then(|v| Timestamp::parse(&v, &Rfc3339).ok())
            .filter(|v| *v >= retain_until)
            .ok_or_else(|| StorageError::Verification("verified retention is too short".into()))?;
        if header_string(headers, "x-amz-version-id").as_deref() != Some(&version)
            || header_string(headers, "x-amz-checksum-sha256").as_deref() != Some(checksum_base64)
            || header_string(headers, "content-length").and_then(|v| v.parse().ok()) != Some(size)
            || header_string(headers, "x-amz-object-lock-mode").as_deref() != Some("COMPLIANCE")
        {
            return Err(StorageError::Verification(
                "retained document version did not match".into(),
            ));
        }
        Ok(RetainedVersion {
            key: key.into(),
            version_id: version,
            retain_until: actual_until,
        })
    }
}
