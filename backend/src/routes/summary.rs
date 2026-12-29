use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{Datelike, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{
    db::AppState,
    domain::schedule::{compute_day_snapshot, resolve_room_for_date, DayProgress, ResolvedClass},
    error::AppError,
};

#[derive(Debug, Deserialize)]
pub struct SummaryQuery {
    pub date: Option<String>,
    pub now_minute: Option<i32>,
}

#[derive(Debug, FromRow)]
struct DayBlockRow {
    block_id: i64,
    subject_id: i64,
    subject_name: String,
    subject_color: String,
    start_minute: i32,
    duration_minutes: i32,
    base_room: String,
    override_room: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct UpcomingTask {
    pub id: i64,
    pub subject_id: i64,
    pub subject_name: String,
    pub subject_color: String,
    pub title: String,
    pub kind: String,
    pub due_date: String,
    pub weight_percent: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct SummaryResponse {
    pub date: String,
    pub current_class: Option<ResolvedClass>,
    pub next_class: Option<ResolvedClass>,
    pub day_progress: DayProgress,
    pub upcoming_tasks: Vec<UpcomingTask>,
    pub notifications_paused: bool,
}

pub async fn get_summary(
    State(state): State<AppState>,
    Query(query): Query<SummaryQuery>,
) -> Result<Json<SummaryResponse>, AppError> {
    let now_local = Local::now();
    let date = match query.date {
        Some(raw) => NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
            .map_err(|_| AppError::BadRequest("date must be formatted as YYYY-MM-DD".into()))?,
        None => now_local.date_naive(),
    };
    let date_str = date.format("%Y-%m-%d").to_string();
    let now_minute = query
        .now_minute
        .unwrap_or_else(|| (now_local.hour() * 60 + now_local.minute()) as i32);
    let weekday = date.weekday().number_from_monday() as i32;

    let paused_val: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'notifications_paused'")
            .fetch_optional(&state.pool)
            .await?;
    let notifications_paused = paused_val.as_deref() == Some("true");

    let active_semester: Option<i64> =
        sqlx::query_scalar("SELECT id FROM semesters WHERE is_active = 1 LIMIT 1")
            .fetch_optional(&state.pool)
            .await?;

    let Some(semester_id) = active_semester else {
        return Ok(Json(SummaryResponse {
            date: date_str,
            current_class: None,
            next_class: None,
            day_progress: DayProgress {
                completed_classes: 0,
                total_classes: 0,
                percent: 0.0,
            },
            upcoming_tasks: vec![],
            notifications_paused,
        }));
    };

    let day_rows = sqlx::query_as::<_, DayBlockRow>(
        "SELECT b.id AS block_id, b.subject_id, s.name AS subject_name, s.color AS subject_color,
                b.start_minute, b.duration_minutes, b.room AS base_room, o.room AS override_room
         FROM schedule_blocks b
         JOIN subjects s ON s.id = b.subject_id
         LEFT JOIN room_overrides o ON o.block_id = b.id AND o.override_date = ?
         WHERE s.semester_id = ? AND b.weekday = ?
         ORDER BY b.start_minute ASC",
    )
    .bind(&date_str)
    .bind(semester_id)
    .bind(weekday)
    .fetch_all(&state.pool)
    .await?;

    let resolved: Vec<ResolvedClass> = day_rows
        .into_iter()
        .map(|row| {
            let (room, is_overridden) =
                resolve_room_for_date(&row.base_room, row.override_room.as_deref());
            ResolvedClass {
                block_id: row.block_id,
                subject_id: row.subject_id,
                subject_name: row.subject_name,
                subject_color: row.subject_color,
                start_minute: row.start_minute,
                duration_minutes: row.duration_minutes,
                room,
                is_overridden,
            }
        })
        .collect();

    let (current_class, next_class, day_progress) = compute_day_snapshot(&resolved, now_minute);

    let upcoming_tasks = sqlx::query_as::<_, UpcomingTask>(
        "SELECT e.id, e.subject_id, s.name AS subject_name, s.color AS subject_color,
                e.title, e.kind, e.due_date, e.weight_percent
         FROM evaluations e
         JOIN subjects s ON s.id = e.subject_id
         WHERE s.semester_id = ? AND e.completed = 0 AND e.due_date IS NOT NULL AND e.due_date >= ?
         ORDER BY e.due_date ASC, e.id ASC
         LIMIT 3",
    )
    .bind(semester_id)
    .bind(&date_str)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(SummaryResponse {
        date: date_str,
        current_class,
        next_class,
        day_progress,
        upcoming_tasks,
        notifications_paused,
    }))
}
