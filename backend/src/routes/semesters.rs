use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{db::AppState, error::AppError};

#[derive(Debug, Serialize, FromRow)]
pub struct Semester {
    pub id: i64,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Deserialize)]
pub struct CreateSemester {
    pub name: String,
}

pub async fn list_semesters(State(state): State<AppState>) -> Result<Json<Vec<Semester>>, AppError> {
    let rows = sqlx::query_as::<_, Semester>(
        "SELECT id, name, is_active FROM semesters ORDER BY is_active DESC, id DESC",
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

pub async fn create_semester(
    State(state): State<AppState>,
    Json(payload): Json<CreateSemester>,
) -> Result<(StatusCode, Json<Semester>), AppError> {
    let name = payload.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("Semester name cannot be empty".into()));
    }

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM semesters")
        .fetch_one(&state.pool)
        .await?;
    let is_active = count == 0;

    let result = sqlx::query("INSERT INTO semesters (name, is_active) VALUES (?, ?)")
        .bind(name)
        .bind(is_active)
        .execute(&state.pool)
        .await?;

    let semester = sqlx::query_as::<_, Semester>(
        "SELECT id, name, is_active FROM semesters WHERE id = ?",
    )
    .bind(result.last_insert_rowid())
    .fetch_one(&state.pool)
    .await?;

    Ok((StatusCode::CREATED, Json(semester)))
}

pub async fn activate_semester(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Semester>, AppError> {
    let mut tx = state.pool.begin().await?;

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM semesters WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound);
    }

    sqlx::query("UPDATE semesters SET is_active = 0")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE semesters SET is_active = 1 WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;

    let semester = sqlx::query_as::<_, Semester>(
        "SELECT id, name, is_active FROM semesters WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(semester))
}
