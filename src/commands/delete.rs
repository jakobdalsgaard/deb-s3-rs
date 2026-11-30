use anyhow::Result;

use crate::cli::{DeleteArgs, GlobalOpts};
use crate::gpg;
use crate::logging;
use crate::repo::manifest;
use crate::repo::release::ReleaseFile;
use crate::s3::client::S3Client;

pub async fn run(client: &S3Client, opts: &GlobalOpts, args: &DeleteArgs) -> Result<()> {
    let mut manifests =
        manifest::load_all_manifests(client, &opts.codename, &opts.component).await?;

    let mut total_removed = 0;
    let mut archs = Vec::new();

    for m in &mut manifests {
        let removed = m.remove(
            &args.package,
            args.version.as_deref(),
            args.arch.as_deref(),
        );
        if !removed.is_empty() {
            logging::info(&format!(
                "Removed {} entries from {}/{}",
                removed.len(),
                opts.component,
                m.arch
            ));
            total_removed += removed.len();
            m.write_to_s3(client).await?;
        }
        if !m.entries.is_empty() {
            archs.push(m.arch.clone());
        }
    }

    if total_removed == 0 {
        anyhow::bail!("No matching packages found for '{}'", args.package);
    }

    // Update Release
    if archs.is_empty() {
        archs.push("amd64".to_string());
    }
    let release = ReleaseFile::new(opts, archs);
    release.write_to_s3(client).await?;
    gpg::sign_release(client, opts).await?;

    logging::info(&format!("Deleted {total_removed} package entries."));
    Ok(())
}
