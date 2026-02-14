use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("config: {0}")]
    Config(String),

    #[error("rtsp: {0}")]
    Rtsp(String),

    #[error("webrtc: {0}")]
    WebRTC(#[from] webrtc::Error),

    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl From<AppError> for axum::http::StatusCode {
    fn from(_: AppError) -> Self {
        axum::http::StatusCode::INTERNAL_SERVER_ERROR
    }
}

pub type Result<T> = std::result::Result<T, AppError>;
