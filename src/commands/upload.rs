use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;

use crate::cli::{GlobalOpts, UploadArgs};
use crate::deb::package::DebPackage;
use crate::gpg;
use crate::logging;
use crate::repo::manifest::Manifest;
use crate::repo::release::ReleaseFile;
use crate::s3::client::S3Client;

pub async fn run(client: &S3Client, opts: &GlobalOpts, args: &UploadArgs) -> Result<()> {
    if args.files.is_empty() {
        anyhow::bail!("No .deb files specified");
    }

    // Parse all .deb files
    let mut packages = Vec::new();
    for file in &args.files {
        logging::info(&format!("Parsing {file}..."));
        let pkg = DebPackage::from_path(Path::new(file))?;
        logging::info(&format!(
            "  {} {} {}",
            pkg.name(),
            pkg.version(),
            pkg.arch()
        ));
        packages.push(pkg);
    }

    // Collect all architectures we need to update
    let mut archs: HashSet<String> = HashSet::new();
    for pkg in &packages {
        archs.insert(pkg.arch().to_string());
    }
    if let Some(ref extra) = args.arch {
        for a in extra {
            archs.insert(a.clone());
        }
    }

    // Upload .deb files to pool
    for pkg in &packages {
        let pool_path = pkg.pool_path(&opts.component);

        if args.preserve_versions {
            if client.exists(&pool_path).await? {
                logging::info(&format!(
                    "Skipping {} (already exists, --preserve-versions)",
                    pool_path
                ));
                continue;
            }
        }

        logging::info(&format!("Uploading {} to {pool_path}", pkg.filename));
        client
            .store(&pool_path, pkg.deb_data.clone(), Some("application/vnd.debian.binary-package"))
            .await?;
    }

    // Update manifests for each architecture
    for arch in &archs {
        let mut manifest =
            Manifest::load(client, &opts.codename, &opts.component, arch).await?;

        for pkg in &packages {
            // Add to this arch's manifest if the package is for this arch or "all"
            if pkg.arch() == arch.as_str() || pkg.arch() == "all" {
                let pool_path = pkg.pool_path(&opts.component);
                manifest.add(pkg, &pool_path);
            }
        }

        manifest.write_to_s3(client).await?;
    }

    // Ensure amd64 manifest exists when only "all" packages are present,
    // so apt on amd64 hosts doesn't skip the repo.
    if archs.iter().all(|a| a == "all") {
        let amd64_manifest =
            Manifest::load(client, &opts.codename, &opts.component, "amd64").await?;
        if amd64_manifest.entries.is_empty() {
            amd64_manifest.write_to_s3(client).await?;
        }
        archs.insert("amd64".to_string());
    }

    // Merge existing architectures from the Release file
    let existing = ReleaseFile::read_architectures_from_s3(client, &opts.codename).await?;
    archs.extend(existing);

    // Update Release file
    let all_archs: Vec<String> = archs.into_iter().collect();
    let release = ReleaseFile::new(opts, all_archs);
    release.write_to_s3(client).await?;

    // Sign if requested
    gpg::sign_release(client, opts).await?;

    logging::info("Upload complete.");
    Ok(())
}
