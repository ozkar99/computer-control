use thiserror::Error;

/// Unified error type for `computer-control`.
#[derive(Debug, Error)]
pub enum Error {
    #[error("failed to initialize input backend: {0}")]
    InputInit(#[from] enigo::NewConError),

    #[error("input simulation error: {0}")]
    Input(#[from] enigo::InputError),

    #[error("screen capture error: {0}")]
    Capture(#[from] xcap::XCapError),

    #[error("image encoding error: {0}")]
    Image(#[from] xcap::image::ImageError),

    #[error("monitor not found: {0}")]
    MonitorNotFound(String),

    #[error("window not found: {0}")]
    WindowNotFound(String),

    #[error("invalid key name: {0}")]
    InvalidKey(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("operation not supported on this platform: {0}")]
    Unsupported(&'static str),

    #[error("platform error: {0}")]
    Platform(String),
}

pub type Result<T> = std::result::Result<T, Error>;
