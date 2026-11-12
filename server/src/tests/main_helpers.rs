use std::fs;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, StatusCode};

use crate::test_support::TestResponse;
use crate::{database_pool_with, env_flag, error_response, ok_json, page_from, parse_flag};

#[test]
fn env_flag_accepts_the_original_values() {
    for value in ["1", "t", "T", "TRUE", "true", "True"] {
        assert!(parse_flag(value), "{value:?} should be true");
    }
}

#[test]
fn env_flag_rejects_everything_else() {
    for value in [
        "", "0", "f", "F", "FALSE", "false", "False", "yes", " true", "true ",
    ] {
        assert!(!parse_flag(value), "{value:?} should be false");
    }
}

#[test]
fn env_flag_reads_the_named_environment_variable() {
    let name = format!("YATZY_TEST_ENV_FLAG_{}", std::process::id());

    // The variable name is unique to this test, so setting it can not affect
    // any other test.
    unsafe {
        std::env::set_var(&name, "true");
    }
    assert!(env_flag(&name));

    unsafe {
        std::env::set_var(&name, "false");
    }
    assert!(!env_flag(&name));

    unsafe {
        std::env::remove_var(&name);
    }
    assert!(!env_flag(&name));
}

#[test]
fn error_response_is_a_json_object() {
    let response = error_response(StatusCode::BAD_REQUEST, "something went wrong");

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );
}

#[test]
fn ok_json_uses_the_ok_status() {
    let response = ok_json(serde_json::json!({ "success": true }));

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );
}

#[test]
fn the_database_pool_can_be_built_from_connection_details() {
    // Building the pool does not connect to the database
    let pool = database_pool_with("user", "password", "database");
    drop(pool);
}

#[test]
#[should_panic(expected = "invalid database configuration")]
fn the_database_pool_rejects_invalid_connection_details() {
    let _ = database_pool_with("two words", "password", "database");
}

fn page_request(method: Method, uri: &str) -> Request {
    Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn page_returns_404_when_the_frontend_build_is_missing() {
    let directory = std::env::temp_dir().join(format!("yatzy-page-missing-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();

    let response = page_from(
        directory.to_str().unwrap(),
        page_request(Method::GET, "/login"),
    )
    .await;
    let response = TestResponse::from_response(response).await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);

    let _ = fs::remove_dir_all(&directory);
}

#[tokio::test]
async fn page_serves_the_index_without_caching() {
    let directory = std::env::temp_dir().join(format!("yatzy-page-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("index.html"),
        "<!doctype html><html><body>test frontend</body></html>",
    )
    .unwrap();

    let response = page_from(
        directory.to_str().unwrap(),
        page_request(Method::GET, "/some/page"),
    )
    .await;
    let response = TestResponse::from_response(response).await;

    assert_eq!(response.status, StatusCode::OK);
    assert!(response.body_text().contains("test frontend"));
    assert_eq!(response.header("cache-control"), Some("no-cache"));

    let _ = fs::remove_dir_all(&directory);
}

#[tokio::test]
async fn page_does_not_answer_api_or_non_get_requests() {
    let directory = std::env::temp_dir().join(format!("yatzy-page-api-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("index.html"), "<html></html>").unwrap();

    for (method, uri) in [
        (Method::GET, "/api"),
        (Method::GET, "/api/whatever"),
        (Method::POST, "/login"),
        (Method::PUT, "/some/page"),
    ] {
        let response = page_from(
            directory.to_str().unwrap(),
            page_request(method.clone(), uri),
        )
        .await;
        let response = TestResponse::from_response(response).await;

        assert_eq!(response.status, StatusCode::NOT_FOUND, "uri: {uri}");
        assert_eq!(response.error(), "not found");
        assert!(!response.body_text().contains("<html"));
    }

    let _ = fs::remove_dir_all(&directory);
}
