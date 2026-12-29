use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{db::AppState, error::AppError};

#[derive(Debug, Serialize, FromRow)]
pub struct RoomOverride {
    pub id: i64,
    pub block_id: i64,
    pub override_date: String,
    pub room: String,
}

#[derive(Debug, Serialize, FromRow)]
struct ScheduleBlockRow {
    id: i64,
    subject_id: i64,
    subject_name: String,
    subject_color: String,
    weekday: i32,
    start_minute: i32,
    duration_minutes: i32,
    room: String,
}

#[derive(Debug, Serialize)]
pub struct ScheduleBlockView {
    pub id: i64,
    pub subject_id: i64,
    pub subject_name: String,
    pub subject_color: String,
    pub weekday: i32,
    pub start_minute: i32,
    pub duration_minutes: i32,
    pub room: String,
    pub overrides: Vec<RoomOverride>,
}

#[derive(Debug, Deserialize)]
pub struct CreateScheduleBlock {
    pub subject_id: i64,
    pub weekday: i32,
    pub start_minute: i32,
    pub duration_minutes: i32,
    pub room: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateScheduleBlock {
    pub weekday: Option<i32>,
    pub start_minute: Option<i32>,
    pub duration_minutes: Option<i32>,
    pub room: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SetRoomOverride {
    pub room: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NotificationsPaused {
    pub paused: bool,
}

fn validate_block(
    weekday: i32,
    start_minute: i32,
    duration_minutes: i32,
    room: &str,
) -> Result<(), AppError> {
    if !(1..=7).contains(&weekday) {
        return Err(AppError::BadRequest("weekday must be between 1 and 7".into()));
    }
    if !(0..=1439).contains(&start_minute) {
        return Err(AppError::BadRequest(
            "start_minute must be between 0 and 1439".into(),
        ));
    }
    if duration_minutes <= 0 {
        return Err(AppError::BadRequest(
            "duration_minutes must be positive".into(),
        ));
    }
    if room.trim().is_empty() {
        return Err(AppError::BadRequest("room cannot be empty".into()));
    }
    Ok(())
}

pub async fn list_schedule(
    State(state): State<AppState>,
) -> Result<Json<Vec<ScheduleBlockView>>, AppError> {
    let active_semester: Option<i64> =
        sqlx::query_scalar("SELECT id FROM semesters WHERE is_active = 1 LIMIT 1")
            .fetch_optional(&state.pool)
            .await?;

    let Some(semester_id) = active_semester else {
        return Ok(Json(vec![]));
    };

    let rows = sqlx::query_as::<_, ScheduleBlockRow>(
        "SELECT b.id, b.subject_id, s.name AS subject_name, s.color AS subject_color,
                b.weekday, b.start_minute, b.duration_minutes, b.room
         FROM schedule_blocks b
         JOIN subjects s ON s.id = b.subject_id
         WHERE s.semester_id = ?
         ORDER BY b.weekday ASC, b.start_minute ASC",
    )
    .bind(semester_id)
    .fetch_all(&state.pool)
    .await?;

    let overrides = sqlx::query_as::<_, RoomOverride>(
        "SELECT o.id, o.block_id, o.override_date, o.room
         FROM room_overrides o
         JOIN schedule_blocks b ON b.id = o.block_id
         JOIN subjects s ON s.id = b.subject_id
         WHERE s.semester_id = ?
         ORDER BY o.override_date ASC",
    )
    .bind(semester_id)
    .fetch_all(&state.pool)
    .await?;

    let views = rows
        .into_iter()
        .map(|row| {
            let block_overrides = overrides
                .iter()
                .filter(|o| o.block_id == row.id)
                .map(|o| RoomOverride {
                    id: o.id,
                    block_id: o.block_id,
                    override_date: o.override_date.clone(),
                    room: o.room.clone(),
                })
                .collect();

            ScheduleBlockView {
                id: row.id,
                subject_id: row.subject_id,
                subject_name: row.subject_name,
                subject_color: row.subject_color,
                weekday: row.weekday,
                start_minute: row.start_minute,
                duration_minutes: row.duration_minutes,
                room: row.room,
                overrides: block_overrides,
            }
        })
        .collect();

    Ok(Json(views))
}

pub async fn create_schedule_block(
    State(state): State<AppState>,
    Json(payload): Json<CreateScheduleBlock>,
) -> Result<(StatusCode, Json<ScheduleBlockView>), AppError> {
    validate_block(
        payload.weekday,
        payload.start_minute,
        payload.duration_minutes,
        &payload.room,
    )?;

    let room = payload.room.trim();
    let result = sqlx::query(
        "INSERT INTO schedule_blocks (subject_id, weekday, start_minute, duration_minutes, room)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(payload.subject_id)
    .bind(payload.weekday)
    .bind(payload.start_minute)
    .bind(payload.duration_minutes)
    .bind(room)
    .execute(&state.pool)
    .await?;

    let row = sqlx::query_as::<_, ScheduleBlockRow>(
        "SELECT b.id, b.subject_id, s.name AS subject_name, s.color AS subject_color,
                b.weekday, b.start_minute, b.duration_minutes, b.room
         FROM schedule_blocks b
         JOIN subjects s ON s.id = b.subject_id
         WHERE b.id = ?",
    )
    .bind(result.last_insert_rowid())
    .fetch_one(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(ScheduleBlockView {
            id: row.id,
            subject_id: row.subject_id,
            subject_name: row.subject_name,
            subject_color: row.subject_color,
            weekday: row.weekday,
            start_minute: row.start_minute,
            duration_minutes: row.duration_minutes,
            room: row.room,
            overrides: vec![],
        }),
    ))
}

pub async fn update_schedule_block(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateScheduleBlock>,
) -> Result<Json<ScheduleBlockView>, AppError> {
    let existing = sqlx::query_as::<_, ScheduleBlockRow>(
        "SELECT b.id, b.subject_id, s.name AS subject_name, s.color AS subject_color,
                b.weekday, b.start_minute, b.duration_minutes, b.room
         FROM schedule_blocks b
         JOIN subjects s ON s.id = b.subject_id
         WHERE b.id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let weekday = payload.weekday.unwrap_or(existing.weekday);
    let start_minute = payload.start_minute.unwrap_or(existing.start_minute);
    let duration_minutes = payload.duration_minutes.unwrap_or(existing.duration_minutes);
    let room = payload
        .room
        .map(|r| r.trim().to_string())
        .unwrap_or(existing.room);

    validate_block(weekday, start_minute, duration_minutes, &room)?;

    sqlx::query(
        "UPDATE schedule_blocks
         SET weekday = ?, start_minute = ?, duration_minutes = ?, room = ?
         WHERE id = ?",
    )
    .bind(weekday)
    .bind(start_minute)
    .bind(duration_minutes)
    .bind(&room)
    .bind(id)
    .execute(&state.pool)
    .await?;

    let overrides = sqlx::query_as::<_, RoomOverride>(
        "SELECT id, block_id, override_date, room FROM room_overrides WHERE block_id = ? ORDER BY override_date ASC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(ScheduleBlockView {
        id: existing.id,
        subject_id: existing.subject_id,
        subject_name: existing.subject_name,
        subject_color: existing.subject_color,
        weekday,
        start_minute,
        duration_minutes,
        room,
        overrides,
    }))
}

pub async fn delete_schedule_block(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    let result = sqlx::query("DELETE FROM schedule_blocks WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn upsert_room_override(
    State(state): State<AppState>,
    Path((block_id, date)): Path<(i64, String)>,
    Json(payload): Json<SetRoomOverride>,
) -> Result<Json<RoomOverride>, AppError> {
    NaiveDate::parse_from_str(&date, "%Y-%m-%d")
        .map_err(|_| AppError::BadRequest("date must be formatted as YYYY-MM-DD".into()))?;

    let room = payload.room.trim();
    if room.is_empty() {
        return Err(AppError::BadRequest("room cannot be empty".into()));
    }

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM schedule_blocks WHERE id = ?")
        .bind(block_id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound);
    }

    sqlx::query(
        "INSERT INTO room_overrides (block_id, override_date, room)
         VALUES (?, ?, ?)
         ON CONFLICT(block_id, override_date) DO UPDATE SET room = excluded.room",
    )
    .bind(block_id)
    .bind(&date)
    .bind(room)
    .execute(&state.pool)
    .await?;

    let saved = sqlx::query_as::<_, RoomOverride>(
        "SELECT id, block_id, override_date, room
         FROM room_overrides WHERE block_id = ? AND override_date = ?",
    )
    .bind(block_id)
    .bind(&date)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(saved))
}

pub async fn delete_room_override(
    State(state): State<AppState>,
    Path((block_id, date)): Path<(i64, String)>,
) -> Result<StatusCode, AppError> {
    let result =
        sqlx::query("DELETE FROM room_overrides WHERE block_id = ? AND override_date = ?")
            .bind(block_id)
            .bind(&date)
            .execute(&state.pool)
            .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_notifications_paused(
    State(state): State<AppState>,
) -> Result<Json<NotificationsPaused>, AppError> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'notifications_paused'")
            .fetch_optional(&state.pool)
            .await?;

    Ok(Json(NotificationsPaused {
        paused: value.as_deref() == Some("true"),
    }))
}

pub async fn set_notifications_paused(
    State(state): State<AppState>,
    Json(payload): Json<NotificationsPaused>,
) -> Result<Json<NotificationsPaused>, AppError> {
    let val = if payload.paused { "true" } else { "false" };
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('notifications_paused', ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(val)
    .execute(&state.pool)
    .await?;

    Ok(Json(payload))
}
