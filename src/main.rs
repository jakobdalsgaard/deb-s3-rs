mod cli;
mod commands;
mod deb;
mod error;
mod gpg;
mod logging;
mod repo;
mod s3;

use anyhow::Result;
use clap::Parser;

use cli::{Cli, Commands, GlobalOpts};
use s3::client::S3Client;
use s3::lock::S3Lock;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    let global: GlobalOpts = match &cli.command {
        Commands::Upload(a) => a.global.clone().into(),
        Commands::List(a) => a.global.clone().into(),
        Commands::Show(a) => a.global.clone().into(),
        Commands::Copy(a) => a.global.clone().into(),
        Commands::Delete(a) => a.global.clone().into(),
        Commands::Verify(a) => a.global.clone().into(),
        Commands::Clean(a) => a.global.clone().into(),
        Commands::Refresh(a) => a.global.clone().into(),
    };

    logging::set_quiet(global.quiet);

    let client = S3Client::from_opts(&global).await?;

    // Acquire lock if requested
    let lock: Option<S3Lock<'_>> = if global.lock {
        let l = S3Lock::new(&client);
        l.acquire().await?;
        Some(l)
    } else {
        None
    };

    let result = match cli.command {
        Commands::Upload(args) => commands::upload::run(&client, &global, &args).await,
        Commands::List(args) => commands::list::run(&client, &global, &args).await,
        Commands::Show(args) => commands::show::run(&client, &global, &args).await,
        Commands::Copy(args) => commands::copy::run(&client, &global, &args).await,
        Commands::Delete(args) => commands::delete::run(&client, &global, &args).await,
        Commands::Verify(args) => commands::verify::run(&client, &global, &args).await,
        Commands::Clean(args) => commands::clean::run(&client, &global, &args).await,
        Commands::Refresh(_) => commands::refresh::run(&client, &global).await,
    };

    // Release lock regardless of result
    if let Some(l) = lock {
        l.release().await?;
    }

    result
}
