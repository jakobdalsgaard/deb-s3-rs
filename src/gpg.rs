use std::process::Command;

use anyhow::{Result, bail};

use crate::cli::GlobalOpts;
use crate::logging;
use crate::s3::client::S3Client;

/// Sign the Release file using system gpg and upload InRelease + Release.gpg.
pub async fn sign_release(client: &S3Client, opts: &GlobalOpts) -> Result<()> {
    let sign_with = match &opts.sign {
        Some(key) => key.clone(),
        None => return Ok(()), // No signing requested
    };

    logging::info("Signing Release file...");

    let release_key = format!("dists/{}/Release", opts.codename);
    let release_data = client
        .read(&release_key)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Release file not found at {release_key}"))?;

    let release_content = String::from_utf8_lossy(&release_data).to_string();

    let gpg_provider = opts
        .gpg_provider
        .as_deref()
        .unwrap_or("gpg");

    // Generate detached signature (Release.gpg)
    let detached_sig = gpg_sign(
        gpg_provider,
        &sign_with,
        &release_content,
        true,
        opts.gpg_options.as_deref(),
    )?;

    let gpg_key = format!("dists/{}/Release.gpg", opts.codename);
    client
        .store(&gpg_key, detached_sig.into_bytes(), Some("application/pgp-signature"))
        .await?;

    // Generate inline signature (InRelease)
    let inline_sig = gpg_sign(
        gpg_provider,
        &sign_with,
        &release_content,
        false,
        opts.gpg_options.as_deref(),
    )?;

    let inrelease_key = format!("dists/{}/InRelease", opts.codename);
    client
        .store(&inrelease_key, inline_sig.into_bytes(), Some("application/pgp-signature"))
        .await?;

    logging::info("Release file signed.");
    Ok(())
}

/// Run gpg to sign content.
fn gpg_sign(
    gpg_cmd: &str,
    key_id: &str,
    content: &str,
    detach: bool,
    extra_opts: Option<&str>,
) -> Result<String> {
    let mut cmd = Command::new(gpg_cmd);
    cmd.arg("--armor")
        .arg("--yes")
        .arg("--default-key")
        .arg(key_id)
        .arg("--batch");

    if detach {
        cmd.arg("--detach-sign");
    } else {
        cmd.arg("--clearsign");
    }

    if let Some(opts) = extra_opts {
        for opt in opts.split_whitespace() {
            cmd.arg(opt);
        }
    }

    let output = cmd
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            if let Some(ref mut stdin) = child.stdin {
                stdin.write_all(content.as_bytes())?;
            }
            child.wait_with_output()
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("GPG signing failed: {stderr}");
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}
