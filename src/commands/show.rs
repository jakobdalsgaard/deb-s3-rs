use anyhow::Result;

use crate::cli::{GlobalOpts, ShowArgs};
use crate::deb::control;
use crate::repo::manifest::Manifest;
use crate::s3::client::S3Client;

pub async fn run(client: &S3Client, opts: &GlobalOpts, args: &ShowArgs) -> Result<()> {
    let manifest =
        Manifest::load(client, &opts.codename, &opts.component, &args.arch).await?;

    for entry in &manifest.entries {
        let name = entry.get("Package").map(|s| s.as_str()).unwrap_or("");
        let version = entry.get("Version").map(|s| s.as_str()).unwrap_or("");

        if name == args.package && version == args.version {
            print!("{}", control::serialize_control(entry));
            return Ok(());
        }
    }

    anyhow::bail!(
        "Package {} version {} arch {} not found",
        args.package,
        args.version,
        args.arch
    );
}
