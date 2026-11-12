use axum::http::Method;
use axum::http::StatusCode;

use crate::test_support::{TestApp, ensure_frontend_fixture};

#[tokio::test]
async fn serves_files_from_the_frontend_build() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    let response = app.get("/test-asset.txt").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body_text(), "static asset from the test fixture");
}

#[tokio::test]
async fn serves_the_index_for_the_frontend_root() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    let response = app.get("/").await;

    assert_eq!(response.status, StatusCode::OK);
    assert!(response.body_text().contains("<html"));
}

#[tokio::test]
async fn unknown_pages_fall_back_to_the_index_without_caching() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    for page in ["/login", "/game", "/some/deep/frontend/route"] {
        let response = app.get(page).await;

        assert_eq!(response.status, StatusCode::OK, "page: {page}");
        assert!(
            response.body_text().contains("<html"),
            "page {page} did not get the index"
        );
        assert_eq!(
            response.header("cache-control"),
            Some("no-cache"),
            "page: {page}"
        );
    }
}

#[tokio::test]
async fn head_requests_get_the_page_headers_without_a_body() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    let response = app.head("/login").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.header("cache-control"), Some("no-cache"));
    assert!(response.body.is_empty());
}

#[tokio::test]
async fn non_get_requests_to_pages_are_not_found() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    for method in [Method::POST, Method::PUT, Method::DELETE, Method::PATCH] {
        let response = app
            .send(
                method.clone(),
                "/login",
                None,
                &[],
                axum::body::Body::empty(),
            )
            .await;

        assert_eq!(response.status, StatusCode::NOT_FOUND, "method: {method}");
        assert_eq!(response.error(), "not found");
    }
}

#[tokio::test]
async fn unknown_api_routes_do_not_fall_back_to_the_frontend() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    for uri in ["/api", "/api/does-not-exist", "/api/leaderboard/nope"] {
        let response = app.get(uri).await;

        assert_eq!(response.status, StatusCode::NOT_FOUND, "uri: {uri}");
        assert!(
            !response.body_text().contains("<html"),
            "uri {uri} got the frontend index"
        );
    }

    // Unknown gameapi paths are not part of the api prefix, so the frontend
    // handles them like any other page url.
    let response = app.get("/gameapi/does-not-exist").await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(response.body_text().contains("<html"));
    assert_eq!(response.header("cache-control"), Some("no-cache"));
}

#[tokio::test]
async fn api_routes_still_work_with_the_frontend_fallback() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    // The route exists, so this is the handler's answer and not the fallback
    let response = app.get("/api/leaderboard/topscores").await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not load top scores");

    let response = app.get("/api/me").await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["logged_in"], false);
}

#[tokio::test]
async fn compression_is_negotiated_when_the_client_asks_for_it() {
    ensure_frontend_fixture();
    let app = TestApp::without_database();

    let response = app
        .send(
            Method::GET,
            "/test-asset.txt",
            None,
            &[("accept-encoding", "gzip")],
            axum::body::Body::empty(),
        )
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.header("content-encoding"), Some("gzip"));
    assert!(!response.body.is_empty());
}
