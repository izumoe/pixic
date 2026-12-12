use thiserror::Error;

#[derive(Debug, Error)]
pub enum PixicError {
    #[error("no active document in workspace")]
    NoActiveDocument,
    #[error("document {0} not found")]
    DocumentNotFound(u64),
    #[error("layer {0} not found")]
    LayerNotFound(u32),
    #[error("layer {0} is locked")]
    LayerLocked(u32),
    #[error("frame {0} out of range (frame count: {1})")]
    FrameOutOfRange(usize, usize),
    #[error("invalid canvas dimensions: {0}x{1}")]
    InvalidDimensions(u32, u32),
    #[error("invalid palette index: {0}")]
    InvalidPaletteIndex(u8),
    #[error("invalid color hex '{0}'")]
    InvalidColorHex(String),
    #[error("invalid ASCII art input: {0}")]
    InvalidAsciiInput(String),
    #[error("invalid animation operation: {0}")]
    InvalidAnimOp(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("png encode error: {0}")]
    Png(String),
}

pub type Result<T> = std::result::Result<T, PixicError>;
