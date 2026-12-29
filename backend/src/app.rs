use axum::{
    routing::{get, patch, put},
    Router,
};

use crate::{
    db::AppState,
    routes::{evaluations, schedule, semesters, subjects, summary},
};

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/semesters",
            get(semesters::list_semesters).post(semesters::create_semester),
        )
        .route(
            "/api/semesters/{id}/activate",
            patch(semesters::activate_semester),
        )
        .route(
            "/api/subjects",
            get(subjects::list_subjects).post(subjects::create_subject),
        )
        .route(
            "/api/subjects/{id}",
            patch(subjects::update_subject).delete(subjects::delete_subject),
        )
        .route(
            "/api/evaluations",
            get(evaluations::list_evaluations).post(evaluations::create_evaluation),
        )
        .route(
            "/api/evaluations/{id}",
            patch(evaluations::update_evaluation).delete(evaluations::delete_evaluation),
        )
        .route(
            "/api/schedule",
            get(schedule::list_schedule).post(schedule::create_schedule_block),
        )
        .route(
            "/api/schedule/{id}",
            patch(schedule::update_schedule_block).delete(schedule::delete_schedule_block),
        )
        .route(
            "/api/schedule/{id}/overrides/{date}",
            put(schedule::upsert_room_override).delete(schedule::delete_room_override),
        )
        .route(
            "/api/settings/notifications-paused",
            get(schedule::get_notifications_paused).put(schedule::set_notifications_paused),
        )
        .route("/api/summary", get(summary::get_summary))
        .with_state(state)
}
