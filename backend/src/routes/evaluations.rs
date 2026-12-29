use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, QueryBuilder, Sqlite};

use crate::{db::AppState, error::AppError};

#[derive(Debug, Serialize, FromRow)]
pub struct Evaluation {
    pub id: i64,
    pub subject_id: i64,
    pub title: String,
    pub kind: String,
    pub due_date: Option<String>,
    pub weight_percent: Option<f64>,
    pub grade: Option<f64>,
    pub completed: bool,
}

#[derive(Debug, Deserialize)]
pub struct EvaluationFilter {
    pub subject_id: Option<i64>,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateEvaluation {
    pub subject_id: i64,
    pub title: String,
    pub kind: String,
    pub due_date: Option<String>,
    pub weight_percent: Option<f64>,
    pub grade: Option<f64>,
    pub completed: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateEvaluation {
    pub title: Option<String>,
    pub kind: Option<String>,
    pub due_date: Option<Option<String>>,
    pub weight_percent: Option<Option<f64>>,
    pub grade: Option<Option<f64>>,
    pub completed: Option<bool>,
}

fn validate_weight_and_grade(
    weight_percent: Option<f64>,
    grade: Option<f64>,
) -> Result<(), AppError> {
    if let Some(w) = weight_percent {
        if !(0.0..=100.0).contains(&w) {
            return Err(AppError::BadRequest(
                "weight_percent must be between 0 and 100".into(),
            ));
        }
    }
    if let Some(g) = grade {
        if !(1.0..=7.0).contains(&g) {
            return Err(AppError::BadRequest(
                "grade must be between 1.0 and 7.0".into(),
            ));
        }
    }
    Ok(())
}

pub async fn list_evaluations(
    State(state): State<AppState>,
    Query(filter): Query<EvaluationFilter>,
) -> Result<Json<Vec<Evaluation>>, AppError> {
    let mut qb = QueryBuilder::<Sqlite>::new(
        "SELECT id, subject_id, title, kind, due_date, weight_percent, grade, completed FROM evaluations WHERE 1=1",
    );

    if let Some(subject_id) = filter.subject_id {
        qb.push(" AND subject_id = ").push_bind(subject_id);
    }
    if let Some(from) = filter.from {
        qb.push(" AND due_date >= ").push_bind(from);
    }
    if let Some(to) = filter.to {
        qb.push(" AND due_date <= ").push_bind(to);
    }
    qb.push(" ORDER BY due_date IS NULL ASC, due_date ASC, id ASC");

    let rows = qb
        .build_query_as::<Evaluation>()
        .fetch_all(&state.pool)
        .await?;

    Ok(Json(rows))
}

pub async fn create_evaluation(
    State(state): State<AppState>,
    Json(payload): Json<CreateEvaluation>,
) -> Result<(StatusCode, Json<Evaluation>), AppError> {
    let title = payload.title.trim();
    if title.is_empty() {
        return Err(AppError::BadRequest("Evaluation title cannot be empty".into()));
    }
    let kind = payload.kind.trim();
    if kind.is_empty() {
        return Err(AppError::BadRequest("Evaluation kind cannot be empty".into()));
    }
    validate_weight_and_grade(payload.weight_percent, payload.grade)?;

    let completed = payload.completed.unwrap_or(false);
    let result = sqlx::query(
        "INSERT INTO evaluations (subject_id, title, kind, due_date, weight_percent, grade, completed)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(payload.subject_id)
    .bind(title)
    .bind(kind)
    .bind(&payload.due_date)
    .bind(payload.weight_percent)
    .bind(payload.grade)
    .bind(completed)
    .execute(&state.pool)
    .await?;

    let created = sqlx::query_as::<_, Evaluation>(
        "SELECT id, subject_id, title, kind, due_date, weight_percent, grade, completed
         FROM evaluations WHERE id = ?",
    )
    .bind(result.last_insert_rowid())
    .fetch_one(&state.pool)
    .await?;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_evaluation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateEvaluation>,
) -> Result<Json<Evaluation>, AppError> {
    let existing = sqlx::query_as::<_, Evaluation>(
        "SELECT id, subject_id, title, kind, due_date, weight_percent, grade, completed
         FROM evaluations WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let title = match payload.title {
        Some(t) => {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest("Evaluation title cannot be empty".into()));
            }
            trimmed.to_string()
        }
        None => existing.title,
    };
    let kind = match payload.kind {
        Some(k) => {
            let trimmed = k.trim();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest("Evaluation kind cannot be empty".into()));
            }
            trimmed.to_string()
        }
        None => existing.kind,
    };
    let due_date = payload.due_date.unwrap_or(existing.due_date);
    let weight_percent = payload.weight_percent.unwrap_or(existing.weight_percent);
    let grade = payload.grade.unwrap_or(existing.grade);
    let completed = payload.completed.unwrap_or(existing.completed);

    validate_weight_and_grade(weight_percent, grade)?;

    sqlx::query(
        "UPDATE evaluations
         SET title = ?, kind = ?, due_date = ?, weight_percent = ?, grade = ?, completed = ?
         WHERE id = ?",
    )
    .bind(&title)
    .bind(&kind)
    .bind(&due_date)
    .bind(weight_percent)
    .bind(grade)
    .bind(completed)
    .bind(id)
    .execute(&state.pool)
    .await?;

    let updated = sqlx::query_as::<_, Evaluation>(
        "SELECT id, subject_id, title, kind, due_date, weight_percent, grade, completed
         FROM evaluations WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(updated))
}

pub async fn delete_evaluation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    let result = sqlx::query("DELETE FROM evaluations WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    Ok(StatusCode::NO_CONTENT)
}
