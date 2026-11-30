use std::collections::BTreeMap;

use anyhow::Result;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write;

use crate::deb::control;
use crate::deb::package::DebPackage;
use crate::logging;
use crate::s3::client::S3Client;

/// Represents the Packages manifest for a single arch in a component.
pub struct Manifest {
    /// All package entries, keyed by "name_version_arch".
    pub entries: Vec<BTreeMap<String, String>>,
    pub arch: String,
    pub codename: String,
    pub component: String,
}

impl Manifest {
    /// Load an existing Packages file from S3, or create empty.
    pub async fn load(
        client: &S3Client,
        codename: &str,
        component: &str,
        arch: &str,
    ) -> Result<Self> {
        let key = format!("dists/{codename}/{component}/binary-{arch}/Packages");
        let content = client.read_string(&key).await?;

        let entries = match content {
            Some(ref text) if !text.is_empty() => control::parse_paragraphs(text),
            _ => Vec::new(),
        };

        logging::info(&format!(
            "Loaded manifest for {codename}/{component}/{arch}: {} packages",
            entries.len()
        ));

        Ok(Manifest {
            entries,
            arch: arch.to_string(),
            codename: codename.to_string(),
            component: component.to_string(),
        })
    }

    /// Add or replace a package entry in the manifest.
    pub fn add(&mut self, pkg: &DebPackage, pool_path: &str) {
        let entry = pkg.to_packages_entry(pool_path);

        // Remove existing entries with same Package + Version + Architecture
        let name = pkg.name().to_string();
        let version = pkg.version().to_string();
        let arch = pkg.arch().to_string();

        self.entries.retain(|e| {
            !(e.get("Package").map(|s| s.as_str()) == Some(&name)
                && e.get("Version").map(|s| s.as_str()) == Some(&version)
                && e.get("Architecture").map(|s| s.as_str()) == Some(&arch))
        });

        self.entries.push(entry);
    }

    /// Remove package entries matching name (and optional version/arch).
    pub fn remove(
        &mut self,
        name: &str,
        version: Option<&str>,
        arch: Option<&str>,
    ) -> Vec<BTreeMap<String, String>> {
        let mut removed = Vec::new();
        self.entries.retain(|e| {
            let matches = e.get("Package").map(|s| s.as_str()) == Some(name)
                && version
                    .map(|v| e.get("Version").map(|s| s.as_str()) == Some(v))
                    .unwrap_or(true)
                && arch
                    .map(|a| e.get("Architecture").map(|s| s.as_str()) == Some(a))
                    .unwrap_or(true);
            if matches {
                removed.push(e.clone());
                false
            } else {
                true
            }
        });
        removed
    }

    /// Serialize the manifest to the Packages file format.
    pub fn serialize(&self) -> String {
        self.entries
            .iter()
            .map(|e| control::serialize_control(e))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Write the Packages and Packages.gz files to S3.
    pub async fn write_to_s3(&self, client: &S3Client) -> Result<()> {
        let content = self.serialize();
        let base_key = format!(
            "dists/{}/{}/binary-{}/Packages",
            self.codename, self.component, self.arch
        );

        // Write Packages (uncompressed)
        client
            .store(&base_key, content.as_bytes().to_vec(), Some("text/plain"))
            .await?;

        // Write Packages.gz
        let gz_key = format!("{base_key}.gz");
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(content.as_bytes())?;
        let gz_data = encoder.finish()?;
        client
            .store(&gz_key, gz_data, Some("application/gzip"))
            .await?;

        logging::info(&format!(
            "Wrote manifest: {} ({} entries)",
            base_key,
            self.entries.len()
        ));

        Ok(())
    }

    /// Get all filenames referenced in the manifest.
    pub fn filenames(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|e| e.get("Filename").cloned())
            .collect()
    }
}

/// Load manifests for all architectures that exist in S3 for a codename/component.
pub async fn load_all_manifests(
    client: &S3Client,
    codename: &str,
    component: &str,
) -> Result<Vec<Manifest>> {
    // List binary-* directories to discover architectures
    let prefix = format!("dists/{codename}/{component}/binary-");
    let keys = client.list_keys(&prefix).await?;

    let mut archs = Vec::new();
    for key in &keys {
        // key looks like "dists/stable/main/binary-amd64/Packages"
        if key.contains("/Packages") {
            if let Some(dir) = key.rsplit('/').nth(1) {
                if let Some(arch) = dir.strip_prefix("binary-") {
                    if !archs.contains(&arch.to_string()) {
                        archs.push(arch.to_string());
                    }
                }
            }
        }
    }

    if archs.is_empty() {
        archs.push("amd64".to_string());
    }

    // When only "all" packages exist, also load amd64 so apt doesn't skip the repo.
    if archs.len() == 1 && archs[0] == "all" {
        archs.push("amd64".to_string());
    }

    let mut manifests = Vec::new();
    for arch in &archs {
        let m = Manifest::load(client, codename, component, arch).await?;
        manifests.push(m);
    }
    Ok(manifests)
}
