use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail};
use digest::Digest;
use flate2::read::GzDecoder;
use md5::Md5;
use sha1::Sha1;
use sha2::Sha256;

use crate::deb::control;

/// Represents a parsed .deb package with its control fields and computed hashes.
#[derive(Debug, Clone)]
pub struct DebPackage {
    /// Control fields from the .deb (Package, Version, Architecture, etc.)
    pub fields: BTreeMap<String, String>,
    /// Original .deb file bytes
    pub deb_data: Vec<u8>,
    /// MD5 hash of the .deb file
    pub md5: String,
    /// SHA1 hash of the .deb file
    pub sha1: String,
    /// SHA256 hash of the .deb file
    pub sha256: String,
    /// Size of the .deb file in bytes
    pub size: u64,
    /// Original filename
    pub filename: String,
}

impl DebPackage {
    /// Parse a .deb file from disk.
    pub fn from_path(path: &Path) -> Result<Self> {
        let deb_data = std::fs::read(path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let filename = path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        Self::from_bytes(deb_data, filename)
    }

    /// Parse a .deb from bytes.
    pub fn from_bytes(deb_data: Vec<u8>, filename: String) -> Result<Self> {
        let size = deb_data.len() as u64;

        // Compute hashes
        let md5 = hex::encode(Md5::digest(&deb_data));
        let sha1 = hex::encode(Sha1::digest(&deb_data));
        let sha256 = hex::encode(Sha256::digest(&deb_data));

        // Extract control fields from the .deb ar archive
        let fields = extract_control_fields(&deb_data)?;

        Ok(DebPackage {
            fields,
            deb_data,
            md5,
            sha1,
            sha256,
            size,
            filename,
        })
    }

    pub fn name(&self) -> &str {
        self.fields.get("Package").map(|s| s.as_str()).unwrap_or("")
    }

    pub fn version(&self) -> &str {
        self.fields.get("Version").map(|s| s.as_str()).unwrap_or("")
    }

    pub fn arch(&self) -> &str {
        self.fields
            .get("Architecture")
            .map(|s| s.as_str())
            .unwrap_or("all")
    }

    /// Compute the S3 pool path for this package.
    /// Format: pool/<component>/<first-letter>/<name>/<filename>
    pub fn pool_path(&self, component: &str) -> String {
        let name = self.name();
        let first = &name[..1];
        let filename = &self.filename;
        format!("pool/{component}/{first}/{name}/{filename}")
    }

    /// Build a Packages file entry for this package.
    pub fn to_packages_entry(&self, pool_path: &str) -> BTreeMap<String, String> {
        let mut entry = self.fields.clone();
        entry.insert("Filename".to_string(), pool_path.to_string());
        entry.insert("Size".to_string(), self.size.to_string());
        entry.insert("MD5sum".to_string(), self.md5.clone());
        entry.insert("SHA1".to_string(), self.sha1.clone());
        entry.insert("SHA256".to_string(), self.sha256.clone());
        entry
    }
}

/// Extract control fields from a .deb ar archive.
fn extract_control_fields(deb_data: &[u8]) -> Result<BTreeMap<String, String>> {
    let cursor = std::io::Cursor::new(deb_data);
    let mut archive = ar::Archive::new(cursor);

    while let Some(entry) = archive.next_entry() {
        let mut entry = entry.context("Failed to read ar entry")?;
        let name = std::str::from_utf8(entry.header().identifier())
            .unwrap_or("")
            .to_string();

        if name.starts_with("control.tar") {
            let mut data = Vec::new();
            entry.read_to_end(&mut data)?;
            return parse_control_tar(&name, &data);
        }
    }

    bail!("No control.tar found in .deb archive");
}

/// Parse a control.tar.{gz,xz,zst,uncompressed} to extract the control file.
fn parse_control_tar(name: &str, data: &[u8]) -> Result<BTreeMap<String, String>> {
    let decompressed: Box<dyn Read> = if name.ends_with(".gz") {
        Box::new(GzDecoder::new(data))
    } else if name.ends_with(".xz") {
        Box::new(xz2::read::XzDecoder::new(data))
    } else if name.ends_with(".zst") {
        Box::new(zstd::stream::read::Decoder::new(data)?)
    } else {
        // Uncompressed or unknown — try as-is
        Box::new(std::io::Cursor::new(data.to_vec()))
    };

    let mut tar = tar::Archive::new(decompressed);

    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().to_string();
        // The control file is usually at ./control or control
        if path == "./control" || path == "control" {
            let mut content = String::new();
            entry.read_to_string(&mut content)?;
            return Ok(control::parse_control(&content));
        }
    }

    bail!("No control file found in control.tar");
}
