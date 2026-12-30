use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{db::AppState, error::AppError};

#[derive(Debug, Serialize, FromRow)]
pub struct Material {
    pub id: i64,
    pub subject_id: i64,
    pub original_name: String,
    pub stored_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub uploaded_at: String,
}

#[derive(Debug, Deserialize)]
pub struct DownloadQuery {
    pub download: Option<u8>,
}

pub fn sanitize_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();

    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "file".to_string()
    } else {
        trimmed.to_string()
    }
}

pub async fn list_materials(
    State(state): State<AppState>,
    Path(subject_id): Path<i64>,
) -> Result<Json<Vec<Material>>, AppError> {
    let rows = sqlx::query_as::<_, Material>(
        "SELECT id, subject_id, original_name, stored_name, mime_type, size_bytes, uploaded_at
         FROM materials
         WHERE subject_id = ?
         ORDER BY uploaded_at DESC, id DESC",
    )
    .bind(subject_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

pub async fn upload_material(
    State(state): State<AppState>,
    Path(subject_id): Path<i64>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<Material>), AppError> {
    let subject_exists: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM subjects WHERE id = ?")
            .bind(subject_id)
            .fetch_optional(&state.pool)
            .await?;
    if subject_exists.is_none() {
        return Err(AppError::NotFound);
    }

    let field = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Invalid multipart payload: {e}")))?
        .ok_or_else(|| AppError::BadRequest("No file field provided".into()))?;

    let raw_name = field.file_name().unwrap_or("file").to_string();
    let safe_name = sanitize_filename(&raw_name);
    let mime_type = field
        .content_type()
        .unwrap_or("application/octet-stream")
        .to_string();

    let data = field
        .bytes()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed reading upload: {e}")))?;
    let size_bytes = data.len() as i64;

    tokio::fs::create_dir_all(&state.materials_dir)
        .await
        .map_err(anyhow::Error::from)?;

    let stored_name = format!("{}_{}", Uuid::new_v4(), safe_name);
    let target_path = state.materials_dir.join(&stored_name);
    tokio::fs::write(&target_path, &data)
        .await
        .map_err(anyhow::Error::from)?;

    let uploaded_at = Utc::now().to_rfc3339();
    let result = sqlx::query(
        "INSERT INTO materials (subject_id, original_name, stored_name, mime_type, size_bytes, uploaded_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(subject_id)
    .bind(&safe_name)
    .bind(&stored_name)
    .bind(&mime_type)
    .bind(size_bytes)
    .bind(&uploaded_at)
    .execute(&state.pool)
    .await?;

    let material = sqlx::query_as::<_, Material>(
        "SELECT id, subject_id, original_name, stored_name, mime_type, size_bytes, uploaded_at
         FROM materials WHERE id = ?",
    )
    .bind(result.last_insert_rowid())
    .fetch_one(&state.pool)
    .await?;

    Ok((StatusCode::CREATED, Json(material)))
}

pub async fn serve_material_file(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<DownloadQuery>,
) -> Result<Response, AppError> {
    let material = sqlx::query_as::<_, Material>(
        "SELECT id, subject_id, original_name, stored_name, mime_type, size_bytes, uploaded_at
         FROM materials WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let file_path = state.materials_dir.join(&material.stored_name);
    let bytes = match tokio::fs::read(&file_path).await {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(AppError::NotFound),
        Err(e) => return Err(anyhow::Error::from(e).into()),
    };

    let disposition_kind = if query.download == Some(1) {
        "attachment"
    } else {
        "inline"
    };
    let header_filename = sanitize_filename(&material.original_name);
    let content_disposition = format!("{disposition_kind}; filename=\"{header_filename}\"");

    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&material.mime_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    if let Ok(val) = HeaderValue::from_str(&content_disposition) {
        headers.insert(header::CONTENT_DISPOSITION, val);
    }

    Ok(response)
}

pub async fn delete_material(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    let stored_name: Option<String> =
        sqlx::query_scalar("SELECT stored_name FROM materials WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;

    let Some(stored_name) = stored_name else {
        return Err(AppError::NotFound);
    };

    sqlx::query("DELETE FROM materials WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await?;

    let file_path = state.materials_dir.join(&stored_name);
    if let Err(e) = tokio::fs::remove_file(&file_path).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(anyhow::Error::from(e).into());
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_strips_path_traversal_and_unsafe_chars() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("..\\..\\secret.txt"), "secret.txt");
        assert_eq!(sanitize_filename("guia_1.pdf"), "guia_1.pdf");
        assert_eq!(sanitize_filename("..."), "file");
        assert_eq!(sanitize_filename(""), "file");
    }
}
