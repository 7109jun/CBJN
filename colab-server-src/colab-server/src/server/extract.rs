//! Server-side archive extraction as a job (the second half of `cs restore`).

use super::Shared;
use super::archive;
use super::error::{ApiError, ApiResult};
use crate::common::*;
use axum::{Json, extract::State};

pub async fn start(State(s): State<Shared>, Json(req): Json<ExtractRequest>) -> ApiResult<Json<OpResult>> {
    let src = s.sb.resolve_existing(&req.path)?;
    let meta = tokio::fs::metadata(&src).await?;
    if !meta.is_file() {
        return Err(ApiError::BadRequest("not a regular file".into()));
    }
    let dest = s.sb.resolve_new(&req.dest)?;
    let (size, remove) = (meta.len(), req.remove_archive);
    let job = s.jobs.create("extract", &req.path, &req.dest);
    job.total.store(size, std::sync::atomic::Ordering::Relaxed);
    s.jobs.spawn_blocking(job.clone(), move |job| {
        job.set_message("extracting");
        let n = archive::extract(&src, &dest, &|| job.is_cancelled())?;
        job.done.store(size, std::sync::atomic::Ordering::Relaxed);
        if remove {
            std::fs::remove_file(&src)?;
        }
        job.set_message(format!("extracted {n} files"));
        Ok(())
    });
    Ok(Json(OpResult { job: Some(job.id) }))
}
