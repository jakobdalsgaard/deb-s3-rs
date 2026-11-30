use std::collections::HashSet;

use anyhow::Result;
use chrono::Utc;
use digest::Digest;
use md5::Md5;
use sha1::Sha1;
use sha2::Sha256;

use crate::cli::GlobalOpts;
use crate::logging;
use crate::s3::client::S3Client;

/// Represents the Release file for a distribution.
pub struct ReleaseFile {
    pub codename: String,
    pub origin: Option<String>,
    pub suite: Option<String>,
    pub components: Vec<String>,
    pub architectures: Vec<String>,
}

impl ReleaseFile {
    /// Read the existing architectures from the Release file in S3.
    pub async fn read_architectures_from_s3(client: &S3Client, codename: &str) -> Result<HashSet<String>> {
        let key = format!("dists/{codename}/Release");
        if let Some(data) = client.read(&key).await? {
            let content = String::from_utf8_lossy(&data);
            for line in content.lines() {
                if let Some(archs_str) = line.strip_prefix("Architectures:") {
                    return Ok(archs_str.split_whitespace().map(String::from).collect());
                }
            }
        }
        Ok(HashSet::new())
    }

    pub fn new(opts: &GlobalOpts, architectures: Vec<String>) -> Self {
        ReleaseFile {
            codename: opts.codename.clone(),
            origin: opts.origin.clone(),
            suite: opts.suite.clone(),
            components: vec![opts.component.clone()],
            architectures,
        }
    }

    /// Generate and write the Release file to S3.
    /// Reads existing component files from S3 to compute hashes.
    pub async fn write_to_s3(&self, client: &S3Client) -> Result<()> {
        let mut file_entries = Vec::new();

        // Collect all files that need to be hashed
        for component in &self.components {
            for arch in &self.architectures {
                let packages_key =
                    format!("dists/{}/{}/binary-{}/Packages", self.codename, component, arch);
                let packages_gz_key = format!("{packages_key}.gz");

                // Relative path from dists/<codename>/
                let rel_path = format!("{component}/binary-{arch}/Packages");
                let rel_path_gz = format!("{rel_path}.gz");

                if let Some(data) = client.read(&packages_key).await? {
                    file_entries.push((rel_path, data));
                }
                if let Some(data) = client.read(&packages_gz_key).await? {
                    file_entries.push((rel_path_gz, data));
                }
            }
        }

        let content = self.generate(&file_entries);

        let key = format!("dists/{}/Release", self.codename);
        client
            .store(&key, content.as_bytes().to_vec(), Some("text/plain"))
            .await?;

        logging::info(&format!("Wrote Release file: {key}"));
        Ok(())
    }

    /// Generate the Release file content.
    fn generate(&self, files: &[(String, Vec<u8>)]) -> String {
        let mut out = String::new();

        if let Some(ref origin) = self.origin {
            out.push_str(&format!("Origin: {origin}\n"));
        }
        if let Some(ref suite) = self.suite {
            out.push_str(&format!("Suite: {suite}\n"));
        }

        out.push_str(&format!("Codename: {}\n", self.codename));
        out.push_str(&format!("Date: {}\n", Utc::now().format("%a, %d %b %Y %H:%M:%S UTC")));
        out.push_str(&format!(
            "Architectures: {}\n",
            self.architectures.join(" ")
        ));
        out.push_str(&format!(
            "Components: {}\n",
            self.components.join(" ")
        ));

        // MD5Sum section
        out.push_str("MD5Sum:\n");
        for (path, data) in files {
            let hash = hex::encode(Md5::digest(data));
            out.push_str(&format!(" {hash} {:>8} {path}\n", data.len()));
        }

        // SHA1 section
        out.push_str("SHA1:\n");
        for (path, data) in files {
            let hash = hex::encode(Sha1::digest(data));
            out.push_str(&format!(" {hash} {:>8} {path}\n", data.len()));
        }

        // SHA256 section
        out.push_str("SHA256:\n");
        for (path, data) in files {
            let hash = hex::encode(Sha256::digest(data));
            out.push_str(&format!(" {hash} {:>8} {path}\n", data.len()));
        }

        out
    }
}
