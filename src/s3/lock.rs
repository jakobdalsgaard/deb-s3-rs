use anyhow::Result;

use crate::error::DebS3Error;
use crate::logging;
use crate::s3::client::S3Client;

const LOCK_KEY: &str = ".deb-s3.lock";
const MAX_ATTEMPTS: u32 = 60;
const RETRY_DELAY_MS: u64 = 500;

/// 2-phase distributed lock using S3.
///
/// Phase 1: PutObject to create the lock file, capture ETag.
/// Phase 2: CopyObject with CopySourceIfMatch to verify we still own it.
///
/// This matches the algorithm used by the original Ruby deb-s3.
pub struct S3Lock<'a> {
    client: &'a S3Client,
    lock_id: String,
}

impl<'a> S3Lock<'a> {
    pub fn new(client: &'a S3Client) -> Self {
        let lock_id = uuid::Uuid::new_v4().to_string();
        S3Lock { client, lock_id }
    }

    /// Acquire the lock. Retries up to MAX_ATTEMPTS times.
    pub async fn acquire(&self) -> Result<()> {
        logging::info("Attempting to acquire lock...");

        for attempt in 1..=MAX_ATTEMPTS {
            // Phase 1: Put the lock object
            let etag = self
                .client
                .put_returning_etag(LOCK_KEY, self.lock_id.as_bytes().to_vec())
                .await?;

            // Small delay to allow concurrent writers
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;

            // Phase 2: Copy with ETag condition to verify ownership
            let confirm_key = format!("{LOCK_KEY}.confirm");
            let ok = self
                .client
                .copy_if_match(LOCK_KEY, &confirm_key, &etag)
                .await?;

            if ok {
                logging::info("Lock acquired.");
                return Ok(());
            }

            if attempt < MAX_ATTEMPTS {
                logging::info(&format!(
                    "Lock contention (attempt {attempt}/{MAX_ATTEMPTS}), retrying..."
                ));
                tokio::time::sleep(std::time::Duration::from_millis(RETRY_DELAY_MS)).await;
            }
        }

        Err(DebS3Error::LockTimeout(MAX_ATTEMPTS).into())
    }

    /// Release the lock by deleting the lock objects.
    pub async fn release(&self) -> Result<()> {
        logging::info("Releasing lock...");
        let _ = self.client.remove(LOCK_KEY).await;
        let confirm_key = format!("{LOCK_KEY}.confirm");
        let _ = self.client.remove(&confirm_key).await;
        Ok(())
    }
}
