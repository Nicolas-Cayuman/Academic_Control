use axum::{
    routing::{get, patch},
    Router,
};

use crate::{
    db::AppState,
    routes::{semesters, subjects},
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
        .with_state(state)
}
