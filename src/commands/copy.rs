use anyhow::Result;

use crate::cli::{CopyArgs, GlobalOpts};
use crate::gpg;
use crate::logging;
use crate::repo::manifest;
use crate::repo::manifest::Manifest;
use crate::repo::release::ReleaseFile;
use crate::s3::client::S3Client;

pub async fn run(client: &S3Client, opts: &GlobalOpts, args: &CopyArgs) -> Result<()> {
    // Load source manifests
    let source_manifests =
        manifest::load_all_manifests(client, &opts.codename, &opts.component).await?;

    // Find matching entries
    let mut entries_to_copy = Vec::new();
    for m in &source_manifests {
        for entry in &m.entries {
            let name = entry.get("Package").map(|s| s.as_str()).unwrap_or("");
            if name != args.package {
                continue;
            }
            if let Some(ref v) = args.version {
                if entry.get("Version").map(|s| s.as_str()) != Some(v.as_str()) {
                    continue;
                }
            }
            if let Some(ref a) = args.arch {
                if entry.get("Architecture").map(|s| s.as_str()) != Some(a.as_str()) {
                    continue;
                }
            }
            entries_to_copy.push(entry.clone());
        }
    }

    if entries_to_copy.is_empty() {
        anyhow::bail!("No matching packages found for '{}'", args.package);
    }

    logging::info(&format!(
        "Copying {} entries to {}/{}",
        entries_to_copy.len(),
        args.to_codename,
        args.to_component
    ));

    // Copy .deb files in S3 if the pool path changes
    for entry in &entries_to_copy {
        if let Some(filename) = entry.get("Filename") {
            // Recompute new pool path with target component
            let name = entry.get("Package").map(|s| s.as_str()).unwrap_or("");
            let first = &name[..1];
            let deb_filename = filename.rsplit('/').next().unwrap_or(filename);
            let new_pool_path =
                format!("pool/{}/{first}/{name}/{deb_filename}", args.to_component);

            if filename != &new_pool_path {
                if !client.exists(&new_pool_path).await? {
                    client.copy_object(filename, &new_pool_path).await?;
                }
            }
        }
    }

    // Update target manifests
    let mut archs_seen = std::collections::HashSet::new();
    for entry in &entries_to_copy {
        let arch = entry
            .get("Architecture")
            .map(|s| s.as_str())
            .unwrap_or("amd64");
        archs_seen.insert(arch.to_string());

        let mut target_manifest =
            Manifest::load(client, &args.to_codename, &args.to_component, arch).await?;

        // Build the new entry with updated Filename
        let mut new_entry = entry.clone();
        if let Some(filename) = entry.get("Filename") {
            let name = entry.get("Package").map(|s| s.as_str()).unwrap_or("");
            let first = &name[..1];
            let deb_filename = filename.rsplit('/').next().unwrap_or(filename);
            let new_pool_path =
                format!("pool/{}/{first}/{name}/{deb_filename}", args.to_component);
            new_entry.insert("Filename".to_string(), new_pool_path);
        }
        target_manifest.entries.push(new_entry);
        target_manifest.write_to_s3(client).await?;
    }

    // Ensure amd64 manifest exists when only "all" packages are copied
    if archs_seen.iter().all(|a| a == "all") {
        let amd64_manifest =
            Manifest::load(client, &args.to_codename, &args.to_component, "amd64").await?;
        if amd64_manifest.entries.is_empty() {
            amd64_manifest.write_to_s3(client).await?;
        }
        archs_seen.insert("amd64".to_string());
    }

    // Update Release for target
    let mut target_opts = opts.clone();
    target_opts.codename = args.to_codename.clone();
    target_opts.component = args.to_component.clone();

    // Merge existing architectures from the Release file
    let existing = ReleaseFile::read_architectures_from_s3(client, &target_opts.codename).await?;
    archs_seen.extend(existing);

    let all_archs: Vec<String> = archs_seen.into_iter().collect();
    let release = ReleaseFile::new(&target_opts, all_archs);
    release.write_to_s3(client).await?;
    gpg::sign_release(client, &target_opts).await?;

    logging::info("Copy complete.");
    Ok(())
}
