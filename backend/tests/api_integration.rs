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

#[tokio::test]
async fn evaluations_calendar_filter_and_subject_grade_summary() {
    let pool = init_pool("sqlite::memory:").await.unwrap();
    let state = AppState {
        pool,
        materials_dir: PathBuf::from("/tmp/agenda-test-materials"),
        ntfy_url: None,
        static_dir: None,
    };
    let app = build_router(state);

    let (_, sem) = send_json(
        &app,
        Method::POST,
        "/api/semesters",
        Some(json!({ "name": "2026-1" })),
    )
    .await;
    let sem_id = sem["id"].as_i64().unwrap();

    let (_, subj) = send_json(
        &app,
        Method::POST,
        "/api/subjects",
        Some(json!({ "semester_id": sem_id, "name": "Estructuras de Datos" })),
    )
    .await;
    let subj_id = subj["id"].as_i64().unwrap();

    // Weighted evaluation with grade 5.0 (30%)
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/evaluations",
        Some(json!({
            "subject_id": subj_id,
            "title": "Certamen 1",
            "kind": "prueba",
            "due_date": "2026-04-10",
            "weight_percent": 30.0,
            "grade": 5.0,
            "completed": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Unweighted general task (must appear in calendar, must not alter grade summary)
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/evaluations",
        Some(json!({
            "subject_id": subj_id,
            "title": "Leer capítulo 3",
            "kind": "tarea",
            "due_date": "2026-04-15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Out-of-range grade -> 400 Bad Request
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/evaluations",
        Some(json!({
            "subject_id": subj_id,
            "title": "Nota inválida",
            "kind": "prueba",
            "weight_percent": 20.0,
            "grade": 7.5
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Calendar date-range query
    let (status, cal) = send_json(
        &app,
        Method::GET,
        "/api/evaluations?from=2026-04-01&to=2026-04-30",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cal.as_array().unwrap().len(), 2);

    // Subject grade summary reflects only weighted evaluation (30% at 5.0 -> need 3.57 on remaining 70% for 4.0)
    let (status, subjects) = send_json(&app, Method::GET, "/api/subjects", None).await;
    assert_eq!(status, StatusCode::OK);
    let summary = &subjects[0]["grade_summary"];
    assert_eq!(summary["current_average"], 5.0);
    assert_eq!(summary["evaluated_weight"], 30.0);
    assert_eq!(summary["total_weight"], 30.0);
    assert_eq!(summary["needed_for_pass"], 3.57);
}

#[tokio::test]
async fn schedule_overrides_pause_and_summary_endpoint() {
    let pool = init_pool("sqlite::memory:").await.unwrap();
    let state = AppState {
        pool,
        materials_dir: PathBuf::from("/tmp/agenda-test-materials"),
        ntfy_url: None,
        static_dir: None,
    };
    let app = build_router(state);

    let (_, sem) = send_json(
        &app,
        Method::POST,
        "/api/semesters",
        Some(json!({ "name": "2026-1" })),
    )
    .await;
    let sem_id = sem["id"].as_i64().unwrap();

    let (_, subj) = send_json(
        &app,
        Method::POST,
        "/api/subjects",
        Some(json!({ "semester_id": sem_id, "name": "Sistemas Operativos" })),
    )
    .await;
    let subj_id = subj["id"].as_i64().unwrap();

    // Monday (weekday 1), 08:30-10:00 (510, duration 90), base room B-201
    let (status, block) = send_json(
        &app,
        Method::POST,
        "/api/schedule",
        Some(json!({
            "subject_id": subj_id,
            "weekday": 1,
            "start_minute": 510,
            "duration_minutes": 90,
            "room": "B-201"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let block_id = block["id"].as_i64().unwrap();

    // Single-day room override ONLY for Monday 2026-03-16 -> Lab 3
    let (status, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/schedule/{block_id}/overrides/2026-03-16"),
        Some(json!({ "room": "Lab 3" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Create 4 upcoming tasks -> summary must return only the 3 closest ones
    for (title, due) in [
        ("Tarea 4", "2026-03-30"),
        ("Tarea 1", "2026-03-18"),
        ("Tarea 3", "2026-03-25"),
        ("Tarea 2", "2026-03-20"),
    ] {
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/api/evaluations",
            Some(json!({
                "subject_id": subj_id,
                "title": title,
                "kind": "tarea",
                "due_date": due
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    // Pause notifications toggle
    let (status, _) = send_json(
        &app,
        Method::PUT,
        "/api/settings/notifications-paused",
        Some(json!({ "paused": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Summary on 2026-03-16 at 09:00 (540): overridden room "Lab 3", 3 closest tasks sorted
    let (status, sum_override) = send_json(
        &app,
        Method::GET,
        "/api/summary?date=2026-03-16&now_minute=540",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sum_override["current_class"]["room"], "Lab 3");
    assert_eq!(sum_override["current_class"]["is_overridden"], true);
    assert_eq!(sum_override["notifications_paused"], true);
    let tasks = sum_override["upcoming_tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 3);
    assert_eq!(tasks[0]["title"], "Tarea 1");
    assert_eq!(tasks[1]["title"], "Tarea 2");
    assert_eq!(tasks[2]["title"], "Tarea 3");

    // Summary on next Monday 2026-03-23 at 09:00 (540): back to base room "B-201"
    let (status, sum_base) = send_json(
        &app,
        Method::GET,
        "/api/summary?date=2026-03-23&now_minute=540",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sum_base["current_class"]["room"], "B-201");
    assert_eq!(sum_base["current_class"]["is_overridden"], false);
}

#[tokio::test]
async fn materials_upload_download_and_delete_roundtrip() {
    let materials_dir =
        std::env::temp_dir().join(format!("agenda-materials-test-{}", uuid::Uuid::new_v4()));
    let pool = init_pool("sqlite::memory:").await.unwrap();
    let state = AppState {
        pool,
        materials_dir: materials_dir.clone(),
        ntfy_url: None,
        static_dir: None,
    };
    let app = build_router(state);

    let (_, sem) = send_json(
        &app,
        Method::POST,
        "/api/semesters",
        Some(json!({ "name": "2026-1" })),
    )
    .await;
    let sem_id = sem["id"].as_i64().unwrap();

    let (_, subj) = send_json(
        &app,
        Method::POST,
        "/api/subjects",
        Some(json!({ "semester_id": sem_id, "name": "Álgebra Lineal" })),
    )
    .await;
    let subj_id = subj["id"].as_i64().unwrap();

    // Upload a file with a path-traversal filename
    let boundary = "----AgendaTestBoundary";
    let multipart_body = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"file\"; filename=\"../../guia1.pdf\"\r\n\
         Content-Type: application/pdf\r\n\r\n\
         %PDF-1.4 sample content\r\n\
         --{boundary}--\r\n"
    );

    let upload_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/subjects/{subj_id}/materials"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(multipart_body))
        .unwrap();

    let resp = app.clone().oneshot(upload_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let created: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(created["original_name"], "guia1.pdf");
    let mat_id = created["id"].as_i64().unwrap();
    let stored_name = created["stored_name"].as_str().unwrap().to_string();
    assert!(materials_dir.join(&stored_name).exists());

    // Inline view by default
    let inline_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/materials/{mat_id}/file"))
        .body(Body::empty())
        .unwrap();
    let inline_resp = app.clone().oneshot(inline_req).await.unwrap();
    assert_eq!(inline_resp.status(), StatusCode::OK);
    assert_eq!(
        inline_resp.headers().get("content-disposition").unwrap(),
        "inline; filename=\"guia1.pdf\""
    );

    // Attachment download when ?download=1
    let dl_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/materials/{mat_id}/file?download=1"))
        .body(Body::empty())
        .unwrap();
    let dl_resp = app.clone().oneshot(dl_req).await.unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    assert_eq!(
        dl_resp.headers().get("content-disposition").unwrap(),
        "attachment; filename=\"guia1.pdf\""
    );

    // Delete removes both DB record and disk file
    let (status, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/materials/{mat_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!materials_dir.join(&stored_name).exists());

    let _ = std::fs::remove_dir_all(&materials_dir);
}
