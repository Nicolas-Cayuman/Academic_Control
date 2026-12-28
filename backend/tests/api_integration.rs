use std::path::PathBuf;

use agenda_backend::{
    app::build_router,
    db::{init_pool, AppState},
};
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(v) => builder
            .header("content-type", "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };

    let response = app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

#[tokio::test]
async fn semesters_and_subjects_crud_roundtrip() {
    let pool = init_pool("sqlite::memory:").await.unwrap();
    let state = AppState {
        pool,
        materials_dir: PathBuf::from("/tmp/agenda-test-materials"),
        ntfy_url: None,
        static_dir: None,
    };
    let app = build_router(state);

    // 1. Create first semester -> becomes active automatically
    let (status, sem1) = send_json(
        &app,
        Method::POST,
        "/api/semesters",
        Some(json!({ "name": "2026-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(sem1["name"], "2026-1");
    assert_eq!(sem1["is_active"], true);
    let sem1_id = sem1["id"].as_i64().unwrap();

    // 2. Create second semester -> inactive until activated
    let (status, sem2) = send_json(
        &app,
        Method::POST,
        "/api/semesters",
        Some(json!({ "name": "2026-2" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(sem2["is_active"], false);
    let sem2_id = sem2["id"].as_i64().unwrap();

    // 3. Activate second semester, then switch back to first
    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/semesters/{sem2_id}/activate"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/semesters/{sem1_id}/activate"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 4. Create a subject in semester 1
    let (status, subj) = send_json(
        &app,
        Method::POST,
        "/api/subjects",
        Some(json!({
            "semester_id": sem1_id,
            "name": "Cálculo II",
            "color": "#2563eb"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(subj["name"], "Cálculo II");
    let subj_id = subj["id"].as_i64().unwrap();

    // 5. List subjects for active semester
    let (status, list) = send_json(&app, Method::GET, "/api/subjects", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "Cálculo II");

    // 6. Update subject name
    let (status, updated) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/subjects/{subj_id}"),
        Some(json!({ "name": "Cálculo Vectorial" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["name"], "Cálculo Vectorial");

    // 7. Delete subject -> 204 and list is empty
    let (status, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/subjects/{subj_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, list) = send_json(&app, Method::GET, "/api/subjects", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(list.as_array().unwrap().is_empty());
}
