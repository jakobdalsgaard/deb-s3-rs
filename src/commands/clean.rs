use std::collections::HashSet;

use anyhow::Result;

use crate::cli::{CleanArgs, GlobalOpts};
use crate::logging;
use crate::repo::manifest;
use crate::s3::client::S3Client;

pub async fn run(client: &S3Client, opts: &GlobalOpts, _args: &CleanArgs) -> Result<()> {
    // Collect all filenames referenced in manifests
    let manifests =
        manifest::load_all_manifests(client, &opts.codename, &opts.component).await?;

    let referenced: HashSet<String> = manifests
        .iter()
        .flat_map(|m| m.filenames())
        .collect();

    // List all .deb files in the pool
    let pool_prefix = format!("pool/{}/", opts.component);
    let pool_keys = client.list_keys(&pool_prefix).await?;

    let deb_keys: Vec<String> = pool_keys
        .into_iter()
        .filter(|k| k.ends_with(".deb"))
        .collect();

    let mut removed = 0;
    for key in &deb_keys {
        if !referenced.contains(key) {
            logging::info(&format!("Removing orphaned: {key}"));
            client.remove(key).await?;
            removed += 1;
        }
    }

    println!("Cleaned {removed} orphaned files ({} total pool files)", deb_keys.len());
    Ok(())
}
