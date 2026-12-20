use crate::common::ErrorBody;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use std::io;

#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Unauthorized,
    Forbidden(String),
    NotFound(String),
    Conflict(String),
    RangeNotSatisfiable(u64),
    Internal(String),
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    fn status(&self) -> StatusCode {
        match self {
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::Unauthorized => StatusCode::UNAUTHORIZED,
            ApiError::Forbidden(_) => StatusCode::FORBIDDEN,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::RangeNotSatisfiable(_) => StatusCode::RANGE_NOT_SATISFIABLE,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn message(&self) -> String {
        match self {
            ApiError::BadRequest(m)
            | ApiError::Forbidden(m)
            | ApiError::NotFound(m)
            | ApiError::Conflict(m)
            | ApiError::Internal(m) => m.clone(),
            ApiError::Unauthorized => "missing or invalid token".into(),
            ApiError::RangeNotSatisfiable(size) => format!("range not satisfiable (size {size})"),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let mut resp = (status, Json(ErrorBody { error: self.message() })).into_response();
        if let ApiError::RangeNotSatisfiable(size) = self {
            if let Ok(v) = format!("bytes */{size}").parse() {
                resp.headers_mut().insert(axum::http::header::CONTENT_RANGE, v);
            }
        }
        resp
    }
}

impl From<io::Error> for ApiError {
    fn from(e: io::Error) -> Self {
        use io::ErrorKind::*;
        if e.raw_os_error() == Some(libc::ELOOP) {
            // O_NOFOLLOW hit a symlink
            return ApiError::Forbidden("refusing to follow a symlink".into());
        }
        match e.kind() {
            NotFound => ApiError::NotFound("no such file or directory".into()),
            PermissionDenied => ApiError::Forbidden("permission denied".into()),
            AlreadyExists => ApiError::Conflict("already exists".into()),
            DirectoryNotEmpty => ApiError::Conflict("directory not empty (use recursive delete)".into()),
            NotADirectory => ApiError::BadRequest("not a directory".into()),
            IsADirectory => ApiError::BadRequest("is a directory".into()),
            InvalidInput => ApiError::BadRequest(e.to_string()),
            StorageFull => ApiError::Internal("no space left on device".into()),
            _ => ApiError::Internal(e.to_string()),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for ApiError {}
