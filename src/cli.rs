use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "deb-s3", version, about = "Manage Debian APT repositories on S3")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

/// Resolved global options (non-clap struct used internally).
#[derive(Debug, Clone)]
pub struct GlobalOpts {
    pub bucket: String,
    pub prefix: Option<String>,
    pub codename: String,
    pub component: String,
    pub origin: Option<String>,
    pub suite: Option<String>,
    pub visibility: Option<String>,
    pub sign: Option<String>,
    pub gpg_options: Option<String>,
    pub gpg_provider: Option<String>,
    pub encryption: bool,
    pub cache_control: Option<String>,
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
    pub session_token: Option<String>,
    pub s3_region: Option<String>,
    pub endpoint: Option<String>,
    pub force_path_style: bool,
    pub quiet: bool,
    pub lock: bool,
}

/// Clap-derived global arguments, flattened into each subcommand.
#[derive(clap::Args, Debug, Clone)]
pub struct GlobalArgs {
    /// S3 bucket name
    #[arg(long, env = "DEB_S3_BUCKET")]
    pub bucket: String,

    /// S3 prefix (path prefix for all keys)
    #[arg(long, env = "DEB_S3_PREFIX")]
    pub prefix: Option<String>,

    /// Debian distribution codename
    #[arg(long, default_value = "stable")]
    pub codename: String,

    /// Debian component
    #[arg(long, default_value = "main")]
    pub component: String,

    /// Repository origin
    #[arg(long)]
    pub origin: Option<String>,

    /// Repository suite
    #[arg(long)]
    pub suite: Option<String>,

    /// Object visibility/ACL (public-read, private, nil)
    #[arg(long)]
    pub visibility: Option<String>,

    /// GPG key ID to sign with (enables signing if set)
    #[arg(long)]
    pub sign: Option<String>,

    /// Extra GPG options
    #[arg(long)]
    pub gpg_options: Option<String>,

    /// GPG binary to use
    #[arg(long)]
    pub gpg_provider: Option<String>,

    /// Enable S3 server-side encryption
    #[arg(long)]
    pub encryption: bool,

    /// Cache-Control header for uploaded objects
    #[arg(long)]
    pub cache_control: Option<String>,

    /// AWS access key ID
    #[arg(long, env = "AWS_ACCESS_KEY_ID")]
    pub access_key_id: Option<String>,

    /// AWS secret access key
    #[arg(long, env = "AWS_SECRET_ACCESS_KEY")]
    pub secret_access_key: Option<String>,

    /// AWS session token
    #[arg(long, env = "AWS_SESSION_TOKEN")]
    pub session_token: Option<String>,

    /// S3 region
    #[arg(long, env = "AWS_REGION")]
    pub s3_region: Option<String>,

    /// Custom S3 endpoint URL (for S3-compatible stores)
    #[arg(long, env = "S3_ENDPOINT")]
    pub endpoint: Option<String>,

    /// Use path-style S3 URLs
    #[arg(long)]
    pub force_path_style: bool,

    /// Suppress non-error output
    #[arg(long, short)]
    pub quiet: bool,

    /// Use distributed lock for concurrent access
    #[arg(long)]
    pub lock: bool,
}

impl From<GlobalArgs> for GlobalOpts {
    fn from(a: GlobalArgs) -> Self {
        GlobalOpts {
            bucket: a.bucket,
            prefix: a.prefix,
            codename: a.codename,
            component: a.component,
            origin: a.origin,
            suite: a.suite,
            visibility: a.visibility,
            sign: a.sign,
            gpg_options: a.gpg_options,
            gpg_provider: a.gpg_provider,
            encryption: a.encryption,
            cache_control: a.cache_control,
            access_key_id: a.access_key_id,
            secret_access_key: a.secret_access_key,
            session_token: a.session_token,
            s3_region: a.s3_region,
            endpoint: a.endpoint,
            force_path_style: a.force_path_style,
            quiet: a.quiet,
            lock: a.lock,
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Upload .deb packages to the repository
    Upload(UploadArgs),

    /// List packages in the repository
    List(ListArgs),

    /// Show detailed info about a package
    Show(ShowArgs),

    /// Copy a package to a different codename/component
    Copy(CopyArgs),

    /// Delete packages from the repository
    Delete(DeleteArgs),

    /// Verify manifest entries exist in S3
    Verify(VerifyArgs),

    /// Remove orphaned .deb files from S3 pool
    Clean(CleanArgs),

    /// Refresh the Release file from current repository state
    Refresh(RefreshArgs),
}

#[derive(clap::Args, Debug)]
pub struct UploadArgs {
    /// .deb files to upload
    pub files: Vec<String>,

    #[command(flatten)]
    pub global: GlobalArgs,

    /// Architectures to write manifests for (defaults to package arch)
    #[arg(long, short)]
    pub arch: Option<Vec<String>>,

    /// Preserve existing versions in the manifest
    #[arg(long)]
    pub preserve_versions: bool,
}

#[derive(clap::Args, Debug)]
pub struct ListArgs {
    #[command(flatten)]
    pub global: GlobalArgs,

    /// Show a table with package, version, arch, size and full pool path
    #[arg(long, short)]
    pub long: bool,

    /// Show sizes in exact bytes instead of human-readable units
    #[arg(long)]
    pub bytes: bool,
}

#[derive(clap::Args, Debug)]
pub struct ShowArgs {
    /// Package name
    pub package: String,

    /// Package version
    pub version: String,

    /// Package architecture
    #[arg(default_value = "amd64")]
    pub arch: String,

    #[command(flatten)]
    pub global: GlobalArgs,
}

#[derive(clap::Args, Debug)]
pub struct CopyArgs {
    /// Package name to copy
    pub package: String,

    /// Target codename
    pub to_codename: String,

    /// Target component
    pub to_component: String,

    #[command(flatten)]
    pub global: GlobalArgs,

    /// Version to copy (copies all versions if not specified)
    #[arg(long)]
    pub version: Option<String>,

    /// Architecture to copy
    #[arg(long)]
    pub arch: Option<String>,
}

#[derive(clap::Args, Debug)]
pub struct DeleteArgs {
    /// Package name to delete
    pub package: String,

    #[command(flatten)]
    pub global: GlobalArgs,

    /// Only delete specific version
    #[arg(long)]
    pub version: Option<String>,

    /// Only delete specific architecture
    #[arg(long)]
    pub arch: Option<String>,
}

#[derive(clap::Args, Debug)]
pub struct VerifyArgs {
    #[command(flatten)]
    pub global: GlobalArgs,

    /// Fix manifests by removing entries for missing .deb files
    #[arg(long)]
    pub fix_manifests: bool,
}

#[derive(clap::Args, Debug)]
pub struct CleanArgs {
    #[command(flatten)]
    pub global: GlobalArgs,
}

#[derive(clap::Args, Debug)]
pub struct RefreshArgs {
    #[command(flatten)]
    pub global: GlobalArgs,
}
