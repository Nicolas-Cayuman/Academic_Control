use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{
    db::AppState,
    domain::grades::{calculate_subject_grades, GradeInput, GradeSummary},
    error::AppError,
};

#[derive(Debug, Serialize, FromRow)]
pub struct Subject {
    pub id: i64,
    pub semester_id: i64,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Serialize)]
pub struct SubjectWithGrades {
    #[serde(flatten)]
    pub subject: Subject,
    pub grade_summary: GradeSummary,
}

#[derive(Debug, FromRow)]
struct EvalGradeRow {
    subject_id: i64,
    weight_percent: Option<f64>,
    grade: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct SubjectFilter {
    pub semester_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct CreateSubject {
    pub semester_id: i64,
    pub name: String,
    pub color: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSubject {
    pub name: Option<String>,
    pub color: Option<String>,
}

pub async fn list_subjects(
    State(state): State<AppState>,
    Query(filter): Query<SubjectFilter>,
) -> Result<Json<Vec<SubjectWithGrades>>, AppError> {
    let target_semester_id = match filter.semester_id {
        Some(id) => Some(id),
        None => sqlx::query_scalar::<_, i64>(
            "SELECT id FROM semesters WHERE is_active = 1 LIMIT 1",
        )
        .fetch_optional(&state.pool)
        .await?,
    };

    let Some(semester_id) = target_semester_id else {
        return Ok(Json(vec![]));
    };

    let subjects = sqlx::query_as::<_, Subject>(
        "SELECT id, semester_id, name, color FROM subjects WHERE semester_id = ? ORDER BY name ASC",
    )
    .bind(semester_id)
    .fetch_all(&state.pool)
    .await?;

    let eval_rows = sqlx::query_as::<_, EvalGradeRow>(
        "SELECT e.subject_id, e.weight_percent, e.grade
         FROM evaluations e
         JOIN subjects s ON s.id = e.subject_id
         WHERE s.semester_id = ?",
    )
    .bind(semester_id)
    .fetch_all(&state.pool)
    .await?;

    let result = subjects
        .into_iter()
        .map(|subject| {
            let inputs: Vec<GradeInput> = eval_rows
                .iter()
                .filter(|r| r.subject_id == subject.id)
                .map(|r| GradeInput {
                    weight_percent: r.weight_percent,
                    grade: r.grade,
                })
                .collect();
            let grade_summary = calculate_subject_grades(&inputs, 4.0);
            SubjectWithGrades {
                subject,
                grade_summary,
            }
        })
        .collect();

    Ok(Json(result))
}

pub async fn create_subject(
    State(state): State<AppState>,
    Json(payload): Json<CreateSubject>,
) -> Result<(StatusCode, Json<Subject>), AppError> {
    let name = payload.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("Subject name cannot be empty".into()));
    }
    let color = payload.color.unwrap_or_else(|| "#3b82f6".to_string());

    let result =
        sqlx::query("INSERT INTO subjects (semester_id, name, color) VALUES (?, ?, ?)")
            .bind(payload.semester_id)
            .bind(name)
            .bind(&color)
            .execute(&state.pool)
            .await?;

    let subject = sqlx::query_as::<_, Subject>(
        "SELECT id, semester_id, name, color FROM subjects WHERE id = ?",
    )
    .bind(result.last_insert_rowid())
    .fetch_one(&state.pool)
    .await?;

    Ok((StatusCode::CREATED, Json(subject)))
}

pub async fn update_subject(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateSubject>,
) -> Result<Json<Subject>, AppError> {
    let existing = sqlx::query_as::<_, Subject>(
        "SELECT id, semester_id, name, color FROM subjects WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let new_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest("Subject name cannot be empty".into()));
            }
            trimmed.to_string()
        }
        None => existing.name,
    };
    let new_color = payload.color.unwrap_or(existing.color);

    sqlx::query("UPDATE subjects SET name = ?, color = ? WHERE id = ?")
        .bind(&new_name)
        .bind(&new_color)
        .bind(id)
        .execute(&state.pool)
        .await?;

    let updated = sqlx::query_as::<_, Subject>(
        "SELECT id, semester_id, name, color FROM subjects WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(updated))
}

pub async fn delete_subject(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    let result = sqlx::query("DELETE FROM subjects WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    Ok(StatusCode::NO_CONTENT)
}
