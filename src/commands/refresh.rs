use anyhow::Result;

use crate::cli::GlobalOpts;
use crate::gpg;
use crate::logging;
use crate::repo::manifest;
use crate::repo::release::ReleaseFile;
use crate::s3::client::S3Client;

pub async fn run(client: &S3Client, opts: &GlobalOpts) -> Result<()> {
    let manifests = manifest::load_all_manifests(client, &opts.codename, &opts.component).await?;

    let mut archs = Vec::new();
    for m in &manifests {
        // Write all manifests (including empty ones) so Release can hash them
        m.write_to_s3(client).await?;
        archs.push(m.arch.clone());
    }

    let archs = if archs.is_empty() {
        vec!["amd64".into()]
    } else {
        archs
    };

    let release = ReleaseFile::new(opts, archs);
    release.write_to_s3(client).await?;
    gpg::sign_release(client, opts).await?;

    logging::info("Release file refreshed.");
    Ok(())
}
