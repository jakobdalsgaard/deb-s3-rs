use anyhow::{Context, Result};
use aws_sdk_s3::Client;
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::ObjectCannedAcl;

use crate::cli::GlobalOpts;
use crate::logging;

/// Wrapper around the AWS S3 client with helper methods.
pub struct S3Client {
    client: Client,
    bucket: String,
    prefix: String,
    visibility: Option<String>,
    cache_control: Option<String>,
    encryption: bool,
}

impl S3Client {
    /// Build an S3 client from global CLI options.
    pub async fn from_opts(opts: &GlobalOpts) -> Result<Self> {
        let mut config_loader =
            aws_config::defaults(aws_config::BehaviorVersion::latest());

        if let Some(ref region) = opts.s3_region {
            config_loader =
                config_loader.region(aws_config::Region::new(region.clone()));
        }

        if let Some(ref key) = opts.access_key_id {
            let secret = opts
                .secret_access_key
                .as_deref()
                .unwrap_or_default()
                .to_string();
            let session = opts.session_token.clone();
            let creds = aws_credential_types::Credentials::new(
                key.clone(),
                secret,
                session,
                None,
                "cli",
            );
            config_loader = config_loader.credentials_provider(creds);
        }

        let sdk_config = config_loader.load().await;

        let mut s3_config_builder = aws_sdk_s3::config::Builder::from(&sdk_config);

        if let Some(ref endpoint) = opts.endpoint {
            s3_config_builder = s3_config_builder.endpoint_url(endpoint);
        }

        if opts.force_path_style {
            s3_config_builder = s3_config_builder.force_path_style(true);
        }

        let client = Client::from_conf(s3_config_builder.build());

        Ok(S3Client {
            client,
            bucket: opts.bucket.clone(),
            prefix: opts.prefix.clone().unwrap_or_default(),
            visibility: opts.visibility.clone(),
            cache_control: opts.cache_control.clone(),
            encryption: opts.encryption,
        })
    }

    /// Compute the full S3 key including the prefix.
    pub fn prefixed_key(&self, key: &str) -> String {
        if self.prefix.is_empty() {
            key.to_string()
        } else {
            format!("{}/{}", self.prefix.trim_end_matches('/'), key)
        }
    }

    /// Read an object from S3. Returns None if not found.
    pub async fn read(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let full_key = self.prefixed_key(key);
        logging::info(&format!("S3 GET {full_key}"));
        match self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(&full_key)
            .send()
            .await
        {
            Ok(output) => {
                let bytes = output
                    .body
                    .collect()
                    .await
                    .context("Failed to read S3 response body")?
                    .into_bytes()
                    .to_vec();
                Ok(Some(bytes))
            }
            Err(err) => {
                let service_err = err.into_service_error();
                if service_err.is_no_such_key() {
                    Ok(None)
                } else {
                    Err(anyhow::anyhow!("S3 GET error: {service_err}"))
                }
            }
        }
    }

    /// Read an object as a UTF-8 string. Returns None if not found.
    pub async fn read_string(&self, key: &str) -> Result<Option<String>> {
        match self.read(key).await? {
            Some(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).to_string())),
            None => Ok(None),
        }
    }

    /// Store bytes to S3.
    pub async fn store(
        &self,
        key: &str,
        data: Vec<u8>,
        content_type: Option<&str>,
    ) -> Result<()> {
        let full_key = self.prefixed_key(key);
        logging::info(&format!("S3 PUT {full_key} ({} bytes)", data.len()));
        let mut req = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(&full_key)
            .body(ByteStream::from(data));

        if let Some(ct) = content_type {
            req = req.content_type(ct);
        }

        if let Some(ref vis) = self.visibility {
            if vis != "nil" {
                let acl = match vis.as_str() {
                    "public" | "public-read" => ObjectCannedAcl::PublicRead,
                    "private" => ObjectCannedAcl::Private,
                    "authenticated-read" => ObjectCannedAcl::AuthenticatedRead,
                    other => {
                        return Err(anyhow::anyhow!("Unknown visibility: {other}"));
                    }
                };
                req = req.acl(acl);
            }
        }

        if let Some(ref cc) = self.cache_control {
            req = req.cache_control(cc);
        }

        if self.encryption {
            req =
                req.server_side_encryption(aws_sdk_s3::types::ServerSideEncryption::Aes256);
        }

        req.send().await.map_err(|e| {
            anyhow::anyhow!("S3 PUT error for {full_key}: {e}")
        })?;

        Ok(())
    }

    /// Check if an object exists in S3.
    pub async fn exists(&self, key: &str) -> Result<bool> {
        let full_key = self.prefixed_key(key);
        match self
            .client
            .head_object()
            .bucket(&self.bucket)
            .key(&full_key)
            .send()
            .await
        {
            Ok(_) => Ok(true),
            Err(err) => {
                let service_err = err.into_service_error();
                if service_err.is_not_found() {
                    Ok(false)
                } else {
                    Err(anyhow::anyhow!("S3 HEAD error: {service_err}"))
                }
            }
        }
    }

    /// Delete an object from S3.
    pub async fn remove(&self, key: &str) -> Result<()> {
        let full_key = self.prefixed_key(key);
        logging::info(&format!("S3 DELETE {full_key}"));
        self.client
            .delete_object()
            .bucket(&self.bucket)
            .key(&full_key)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("S3 DELETE error for {full_key}: {e}"))?;
        Ok(())
    }

    /// List object keys under a prefix.
    pub async fn list_keys(&self, prefix: &str) -> Result<Vec<String>> {
        let full_prefix = self.prefixed_key(prefix);
        let mut keys = Vec::new();
        let mut continuation_token: Option<String> = None;

        loop {
            let mut req = self
                .client
                .list_objects_v2()
                .bucket(&self.bucket)
                .prefix(&full_prefix);

            if let Some(ref token) = continuation_token {
                req = req.continuation_token(token);
            }

            let output = req
                .send()
                .await
                .map_err(|e| anyhow::anyhow!("S3 LIST error: {e:#?}"))?;

            if let Some(contents) = output.contents {
                for obj in contents {
                    if let Some(key) = obj.key {
                        // Strip our prefix to return relative keys
                        let relative = if !self.prefix.is_empty() {
                            let pfx =
                                format!("{}/", self.prefix.trim_end_matches('/'));
                            key.strip_prefix(&pfx).unwrap_or(&key).to_string()
                        } else {
                            key
                        };
                        keys.push(relative);
                    }
                }
            }

            if output.is_truncated.unwrap_or(false) {
                continuation_token = output.next_continuation_token;
            } else {
                break;
            }
        }

        Ok(keys)
    }

    /// Copy an S3 object within the same bucket.
    pub async fn copy_object(&self, source_key: &str, dest_key: &str) -> Result<()> {
        let full_source = self.prefixed_key(source_key);
        let full_dest = self.prefixed_key(dest_key);
        let copy_source = format!("{}/{}", self.bucket, full_source);
        logging::info(&format!("S3 COPY {full_source} -> {full_dest}"));

        self.client
            .copy_object()
            .bucket(&self.bucket)
            .copy_source(&copy_source)
            .key(&full_dest)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("S3 COPY error: {e}"))?;

        Ok(())
    }

    /// Raw PutObject returning the ETag.
    pub async fn put_returning_etag(
        &self,
        key: &str,
        data: Vec<u8>,
    ) -> Result<String> {
        let full_key = self.prefixed_key(key);
        let output = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(&full_key)
            .body(ByteStream::from(data))
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("S3 PUT error: {e}"))?;
        Ok(output
            .e_tag()
            .unwrap_or_default()
            .to_string())
    }

    /// CopyObject with ETag condition (for lock acquisition).
    pub async fn copy_if_match(
        &self,
        source_key: &str,
        dest_key: &str,
        etag: &str,
    ) -> Result<bool> {
        let full_source = self.prefixed_key(source_key);
        let full_dest = self.prefixed_key(dest_key);
        let copy_source = format!("{}/{}", self.bucket, full_source);

        match self
            .client
            .copy_object()
            .bucket(&self.bucket)
            .copy_source(&copy_source)
            .key(&full_dest)
            .copy_source_if_match(etag)
            .send()
            .await
        {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }
}
