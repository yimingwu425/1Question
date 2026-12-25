use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use tower::ServiceExt;

fn app() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["files", "exports"] {
        std::fs::create_dir(dir.path().join(sub)).unwrap();
    }
    let db = Connection::open_in_memory().unwrap();
    init_db(&db).unwrap();
    let app = App {
        db: Arc::new(Mutex::new(db)),
        data: dir.path().into(),
        root: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .into(),
    };
    (dir, app)
}
pub(super) async fn call(app: &App, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("Host", "localhost")
        .header("X-Study-Client", "test")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = routes(app.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    (
        status,
        serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap(),
    )
}
#[tokio::test]
async fn legacy_null_exports_on_fresh_db() {
    let (_dir, app) = app();
    let file = uuid::Uuid::new_v4().to_string();
    let pdf = app.data.join("files").join(format!("{file}.pdf"));
    pdf_document::write_text_pdf(
        &app,
        &pdf,
        "Source",
        &[vec![pdf_document::text(50., 60., 11., "Question")]],
    )
    .unwrap();
    let q = json!({"id":"one","subject":"9702","source":"9702_s24_qp_21","question_no":"1","paper_type":"paper2","qp_pages":[1],"qp_file_id":file});
    app.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO questions VALUES('one','9702',?1)",
            [q.to_string()],
        )
        .unwrap();
    for (url, input) in [
        (
            "/api/exports",
            json!({"question_ids":["one"],"mode":"study"}),
        ),
        (
            "/api/basket/export",
            json!({"subject":"9702","ids":["one"]}),
        ),
    ] {
        let (status, v) = call(&app, "POST", url, input).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        let zip = std::fs::File::open(
            app.data
                .join("exports")
                .join(format!("{}.zip", v["id"].as_str().unwrap())),
        )
        .unwrap();
        assert!(zip::ZipArchive::new(zip)
            .unwrap()
            .by_name("student.pdf")
            .is_ok());
    }
}
#[tokio::test]
async fn composition_history_handles_fresh_and_legacy_files() {
    let (_dir, app) = app();
    assert_eq!(
        call(&app, "GET", "/api/compositions", Value::Null).await,
        (StatusCode::OK, json!({"compositions":[]}))
    );
    let d = app.data.join("compositions");
    std::fs::create_dir(&d).unwrap();
    let mut p = json!({"title":"Old","filters":{"subject":"9702"},"paperType":"paper2","mode":"paper","actualMarks":12,"targetMarks":20,"actualQuestions":2});
    for i in 0..2 {
        if i == 1 {
            p["title"] = json!("New");
            p["createdAt"] = json!("2100-01-01T00:00:00Z");
        }
        std::fs::write(
            d.join(format!("{}.json", uuid::Uuid::new_v4())),
            p.to_string(),
        )
        .unwrap();
    }
    let (code, v) = call(&app, "GET", "/api/compositions", Value::Null).await;
    assert_eq!(code, StatusCode::OK);
    let rows = v["compositions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["title"], "New");
    assert_eq!(rows[1]["subject"], "9702");
    assert_eq!(rows[1]["questionCount"], 2);
    assert!(rows[1]["createdAt"].is_string());
}
#[tokio::test]
async fn uninstall_prunes_only_unreferenced_sources_and_basket_items() {
    let (_dir, app) = app();
    let mut paths = vec![];
    {
        let db = app.db.lock().unwrap();
        for (pack, sources) in [
            ("drop", json!([{"sha256":"a"},{"sha256":"b"}])),
            ("keep", json!([{"sha256":"b"}])),
        ] {
            db.execute(
                "INSERT INTO qpacks VALUES(?1,'now',?2)",
                params![pack, json!({"sources":sources}).to_string()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO questions VALUES(?1,'9702',?2)",
                params![pack, json!({"id":pack}).to_string()],
            )
            .unwrap();
            db.execute("INSERT INTO qpack_questions VALUES(?1,?1)", [pack])
                .unwrap();
        }
        for hash in ["a", "b"] {
            let id = uuid::Uuid::new_v4().to_string();
            db.execute("INSERT INTO imports VALUES(?1,?2,'{}')", params![id, hash])
                .unwrap();
            let path = app.data.join("files").join(format!("{id}.pdf"));
            std::fs::write(&path, b"fixture").unwrap();
            paths.push(path);
        }
        db.execute(
            "INSERT INTO baskets VALUES('9702','[\"drop\",\"keep\"]')",
            [],
        )
        .unwrap();
    }
    let (code, v) = call(&app, "DELETE", "/api/qpacks/drop", Value::Null).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["removed_questions"], 1);
    assert!(!paths[0].exists());
    assert!(paths[1].is_file());
    assert_eq!(
        app.db
            .lock()
            .unwrap()
            .query_row("SELECT ids FROM baskets", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "[\"keep\"]"
    );
    assert_eq!(
        call(&app, "DELETE", "/api/qpacks/drop", Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn questions_route_accepts_repeated_multi_value_facet_params() {
    let (_dir, app) = app();
    {
        let db = app.db.lock().unwrap();
        for q in [
            json!({
                "id": "q1",
                "subject": "9702",
                "source": "9702_s24_12",
                "question_no": "1",
                "paper_type": "paper1",
                "year": 2024,
                "marks": 1,
                "legacy_metadata": {
                    "question": {"confidence": "high", "needs_review": 0},
                    "paper": {"season": "s", "component": "12", "variant": "2", "source_type": "past_paper"},
                    "tags": [{"tag_id": "t1", "tag_role": "primary", "topic": "A"}]
                }
            }),
            json!({
                "id": "q2",
                "subject": "9702",
                "source": "9702_w24_22",
                "question_no": "2",
                "paper_type": "paper2",
                "year": 2024,
                "marks": 5,
                "legacy_metadata": {
                    "question": {"confidence": "high", "needs_review": 0},
                    "paper": {"season": "w", "component": "22", "variant": "2", "source_type": "past_paper"},
                    "tags": [{"tag_id": "t2", "tag_role": "primary", "topic": "B"}]
                }
            }),
            json!({
                "id": "q3",
                "subject": "9702",
                "source": "9702_m24_22",
                "question_no": "3",
                "paper_type": "paper2",
                "year": 2024,
                "marks": 5,
                "legacy_metadata": {
                    "question": {"confidence": "high", "needs_review": 0},
                    "paper": {"season": "m", "component": "22", "variant": "2", "source_type": "past_paper"},
                    "tags": [{"tag_id": "t1", "tag_role": "primary", "topic": "A"}]
                }
            }),
            json!({
                "id": "e1",
                "subject": "9708",
                "source": "9708_s24_22",
                "question_no": "1(a)",
                "paper_type": "paper2",
                "year": 2024,
                "marks": 4,
                "legacy_metadata": {
                    "question": {"confidence": "high", "needs_review": 0},
                    "paper": {"season": "s", "component": "22", "variant": "2", "source_type": "past_paper"},
                    "tags": [{"tag_id": "e1", "tag_role": "primary", "topic": "Macro"}]
                }
            }),
            json!({
                "id": "e2",
                "subject": "9708",
                "source": "9708_s24_22",
                "question_no": "2(a)",
                "paper_type": "paper2",
                "year": 2024,
                "marks": 12,
                "legacy_metadata": {
                    "question": {"confidence": "high", "needs_review": 0},
                    "paper": {"season": "s", "component": "22", "variant": "2", "source_type": "past_paper"},
                    "tags": [{"tag_id": "e2", "tag_role": "primary", "topic": "Micro"}]
                }
            }),
        ] {
            db.execute(
                "INSERT INTO questions(id,subject,data) VALUES(?1,?2,?3)",
                params![
                    q["id"].as_str().unwrap(),
                    q["subject"].as_str().unwrap(),
                    q.to_string()
                ],
            )
            .unwrap();
        }
    }

    let (status, body) = call(
        &app,
        "GET",
        "/api/questions?subject=9702&topic=A&topic=B&season=s&season=w",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut ids: Vec<&str> = body["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["id"].as_str().unwrap())
        .collect();
    ids.sort();
    assert_eq!(ids, vec!["q1", "q2"]);

    let (status, body) = call(
        &app,
        "GET",
        "/api/questions?subject=9708&paperType=paper2dr&paperType=paper2essay",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut ids: Vec<&str> = body["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["id"].as_str().unwrap())
        .collect();
    ids.sort();
    assert_eq!(ids, vec!["e1", "e2"]);

    let (status, _) = call(
        &app,
        "GET",
        "/api/questions?subject=9708&paperType=paper2dr&paperType=invalid",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
