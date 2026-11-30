use thiserror::Error;

#[derive(Error, Debug)]
pub enum DebS3Error {
    #[error("Failed to acquire lock after {0} attempts")]
    LockTimeout(u32),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
