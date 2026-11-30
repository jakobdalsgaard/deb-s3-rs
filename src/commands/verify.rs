use anyhow::Result;

use crate::cli::{GlobalOpts, VerifyArgs};
use crate::logging;
use crate::repo::manifest;
use crate::s3::client::S3Client;

pub async fn run(client: &S3Client, opts: &GlobalOpts, args: &VerifyArgs) -> Result<()> {
    let mut manifests =
        manifest::load_all_manifests(client, &opts.codename, &opts.component).await?;

    let mut missing_count = 0;
    let mut ok_count = 0;

    for m in &mut manifests {
        let mut to_remove = Vec::new();

        for (i, entry) in m.entries.iter().enumerate() {
            let filename = match entry.get("Filename") {
                Some(f) => f.clone(),
                None => continue,
            };
            let name = entry.get("Package").map(|s| s.as_str()).unwrap_or("?");
            let version = entry.get("Version").map(|s| s.as_str()).unwrap_or("?");

            if client.exists(&filename).await? {
                ok_count += 1;
            } else {
                missing_count += 1;
                eprintln!("MISSING: {name} {version} -> {filename}");
                if args.fix_manifests {
                    to_remove.push(i);
                }
            }
        }

        if args.fix_manifests && !to_remove.is_empty() {
            // Remove in reverse order to preserve indices
            for &i in to_remove.iter().rev() {
                m.entries.remove(i);
            }
            m.write_to_s3(client).await?;
            logging::info(&format!(
                "Fixed manifest for {}: removed {} missing entries",
                m.arch,
                to_remove.len()
            ));
        }
    }

    println!("Verified: {ok_count} OK, {missing_count} missing");

    if missing_count > 0 && !args.fix_manifests {
        eprintln!("Run with --fix-manifests to remove missing entries.");
    }

    Ok(())
}
