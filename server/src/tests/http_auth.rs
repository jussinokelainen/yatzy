use axum::http::StatusCode;
use serde_json::json;

use crate::test_support::{TestApp, hash_token};

fn credentials(username: &str, password: &str) -> serde_json::Value {
    json!({ "username": username, "password": password })
}

const PASSWORD: &str = "correct horse battery";

// ----- registration ---------------------------------------------------------

#[tokio::test]
async fn register_creates_a_disallowed_user_and_a_session() {
    let app = TestApp::new(false).await;

    let response = app
        .post_json("/api/register", credentials("  alice  ", PASSWORD))
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(response.json["username"], "alice");
    assert_eq!(response.json["allowed"], false);

    let cookie = response.set_cookie().expect("register sets a cookie");
    assert!(cookie.starts_with("yatzy_session="));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Lax"));
    assert!(!cookie.contains("Secure"));

    let client = app.db().await;
    let row = client
        .query_one(
            "SELECT allowed, username FROM users WHERE lower(username) = 'alice'",
            &[],
        )
        .await
        .unwrap();
    assert!(!row.get::<_, bool>(0));
    assert_eq!(row.get::<_, String>(1), "alice");

    // Only the hash of the token is stored in the database
    let token = response.token().expect("token in the cookie");
    let stored: Vec<u8> = client
        .query_one("SELECT token_hash FROM sessions", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(stored, hash_token(&token));
    assert_ne!(stored, token.as_bytes());
    assert_eq!(app.session_count().await, 1);
}

#[tokio::test]
async fn register_allows_new_users_when_the_flag_is_set() {
    let app = TestApp::new(true).await;

    let response = app
        .post_json("/api/register", credentials("bob", PASSWORD))
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["allowed"], true);
    assert_eq!(
        app.scalar_i64("SELECT count(*) FROM users WHERE allowed")
            .await,
        1
    );
}

#[tokio::test]
async fn register_rejects_invalid_json_and_an_empty_body() {
    let app = TestApp::new(true).await;

    let response = app.post_raw("/api/register", "not json").await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "invalid request");

    let response = app.post_raw("/api/register", "").await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "invalid request");
}

#[tokio::test]
async fn register_rejects_missing_fields() {
    let app = TestApp::new(true).await;

    for body in [
        json!({}),
        json!({ "username": "alice" }),
        json!({ "password": PASSWORD }),
    ] {
        let response = app.post_json("/api/register", body.clone()).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "body: {body}");
        assert_eq!(
            response.error(),
            "username must be 3-32 characters and password 8-72 characters long"
        );
    }
}

#[tokio::test]
async fn register_validates_the_username_and_password_length() {
    let app = TestApp::new(true).await;
    let expected = "username must be 3-32 characters and password 8-72 characters long";

    let cases = [
        ("ab", PASSWORD),
        ("   ab   ", PASSWORD),
        (&"a".repeat(33), PASSWORD),
        ("alice", "short"),
        ("alice", &"p".repeat(73)),
    ];

    for (username, password) in cases {
        let response = app
            .post_json("/api/register", credentials(username, password))
            .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "username: {username:?}, password length: {}",
            password.len()
        );
        assert_eq!(response.error(), expected);
    }

    // The boundary values are accepted
    let response = app
        .post_json(
            "/api/register",
            credentials(&"a".repeat(32), &"p".repeat(72)),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);

    let response = app
        .post_json("/api/register", credentials("abc", "12345678"))
        .await;
    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test]
async fn register_rejects_a_taken_username_case_insensitively() {
    let app = TestApp::new(true).await;

    let response = app
        .post_json("/api/register", credentials("Alice", PASSWORD))
        .await;
    assert_eq!(response.status, StatusCode::OK);

    for username in ["Alice", "alice", "ALICE", "  alice  "] {
        let response = app
            .post_json("/api/register", credentials(username, PASSWORD))
            .await;
        assert_eq!(
            response.status,
            StatusCode::CONFLICT,
            "username: {username:?}"
        );
        assert_eq!(response.error(), "username already taken");
    }

    assert_eq!(app.scalar_i64("SELECT count(*) FROM users").await, 1);
}

#[tokio::test]
async fn register_marks_the_cookie_secure_behind_https() {
    let app = TestApp::new(true).await;

    let response = app
        .post_json_with_headers(
            "/api/register",
            credentials("alice", PASSWORD),
            &[("x-forwarded-proto", "https")],
        )
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert!(response.set_cookie().unwrap().contains("; Secure"));

    let response = app
        .post_json_with_headers(
            "/api/register",
            credentials("bob", PASSWORD),
            &[("x-forwarded-proto", "http")],
        )
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert!(!response.set_cookie().unwrap().contains("Secure"));
}

// ----- login ----------------------------------------------------------------

#[tokio::test]
async fn login_returns_the_user_and_a_new_session() {
    let app = TestApp::new(false).await;
    let id = app.create_allowed_user("alice", PASSWORD).await;

    let response = app
        .post_json("/api/login", credentials("alice", PASSWORD))
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(response.json["username"], "alice");
    assert_eq!(response.json["allowed"], true);
    assert!(response.session_cookie().is_some());
    assert_eq!(app.session_count().await, 1);

    app.set_allowed(id, false).await;
    let response = app
        .post_json("/api/login", credentials("alice", PASSWORD))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["allowed"], false);
    assert_eq!(app.session_count().await, 2);
}

#[tokio::test]
async fn login_is_case_insensitive_and_trims_the_username() {
    let app = TestApp::new(true).await;
    app.create_allowed_user("Alice", PASSWORD).await;

    let response = app
        .post_json("/api/login", credentials("  aLiCe  ", PASSWORD))
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["username"], "Alice");
}

#[tokio::test]
async fn login_rejects_a_wrong_password_or_unknown_user() {
    let app = TestApp::new(true).await;
    app.create_allowed_user("alice", PASSWORD).await;

    let response = app
        .post_json("/api/login", credentials("alice", "wrong password"))
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.error(), "invalid username or password");

    let response = app
        .post_json("/api/login", credentials("nobody", PASSWORD))
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.error(), "invalid username or password");

    assert_eq!(app.session_count().await, 0);
}

#[tokio::test]
async fn login_rejects_invalid_json() {
    let app = TestApp::new(true).await;

    let response = app.post_raw("/api/login", "{}").await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);

    let response = app.post_raw("/api/login", "not json").await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "invalid request");
}

#[tokio::test]
async fn login_fails_for_a_user_without_a_password_hash() {
    let app = TestApp::new(true).await;
    let client = app.db().await;
    client
        .execute(
            "INSERT INTO users (username, password_hash) VALUES ('nohash', NULL)",
            &[],
        )
        .await
        .unwrap();

    let response = app
        .post_json("/api/login", credentials("nohash", PASSWORD))
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not log in");
}

// ----- logout ---------------------------------------------------------------

#[tokio::test]
async fn logout_deletes_the_session_and_clears_the_cookie() {
    let app = TestApp::new(true).await;
    let (_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    // Registration and login each created a session
    assert_eq!(app.session_count().await, 2);
    let token = cookie.split_once('=').unwrap().1.to_string();

    let response = app.post_as("/api/logout", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(app.session_count().await, 1);

    // The session of the cookie that was sent is gone
    let remaining = app
        .db()
        .await
        .query_opt(
            "SELECT 1 FROM sessions WHERE token_hash = $1",
            &[&hash_token(&token)],
        )
        .await
        .unwrap();
    assert!(remaining.is_none());

    let cookie = response.set_cookie().unwrap();
    assert!(cookie.starts_with("yatzy_session=;"));
    assert!(cookie.contains("Max-Age=-1"));
}

#[tokio::test]
async fn logout_without_a_cookie_still_succeeds() {
    let app = TestApp::new(true).await;

    let response = app.post_raw("/api/logout", "").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert!(response.set_cookie().unwrap().contains("Max-Age=-1"));
}

#[tokio::test]
async fn logout_ignores_unknown_and_malformed_tokens() {
    let app = TestApp::new(true).await;

    for cookie in [
        "yatzy_session=short",
        "yatzy_session=unknown-token-that-is-long-enough",
    ] {
        let response = app.post_as("/api/logout", cookie).await;
        assert_eq!(response.status, StatusCode::OK);
    }

    assert_eq!(app.session_count().await, 0);
}

// ----- me -------------------------------------------------------------------

#[tokio::test]
async fn me_reports_a_logged_out_visitor() {
    let app = TestApp::new(true).await;

    let response = app.get("/api/me").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["logged_in"], false);
    assert_eq!(response.json["username"], serde_json::Value::Null);
}

#[tokio::test]
async fn me_reports_the_logged_in_user() {
    let app = TestApp::new(false).await;
    let id = app.create_allowed_user("alice", PASSWORD).await;

    let cookie = app.login_cookie("alice", PASSWORD).await;
    let response = app.get_as("/api/me", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["logged_in"], true);
    assert_eq!(response.json["username"], "alice");
    assert_eq!(response.json["allowed"], true);

    app.set_allowed(id, false).await;
    let response = app.get_as("/api/me", &cookie).await;
    assert_eq!(response.json["logged_in"], true);
    assert_eq!(response.json["allowed"], false);
}

#[tokio::test]
async fn me_reports_invalid_and_unknown_sessions_as_logged_out() {
    let app = TestApp::new(true).await;

    for cookie in [
        "yatzy_session=short".to_string(),
        "yatzy_session=this-token-does-not-exist".to_string(),
        "other=value".to_string(),
    ] {
        let response = app.get_as("/api/me", &cookie).await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.json["logged_in"], false);
    }
}

#[tokio::test]
async fn me_reports_an_expired_session_as_logged_out_and_deletes_it() {
    let app = TestApp::new(true).await;
    let id = app.create_allowed_user("alice", PASSWORD).await;
    let token = "expired-token-that-is-long-enough";
    let cookie = app.insert_session(id, token, -60).await;
    assert_eq!(app.session_count().await, 1);

    let response = app.get_as("/api/me", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["logged_in"], false);
    assert_eq!(app.session_count().await, 0);
}

#[tokio::test]
async fn me_accepts_the_cookie_among_other_cookies() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app
        .get_as("/api/me", &format!("other=1; {cookie}; another=2"))
        .await;

    assert_eq!(response.json["logged_in"], true);
    assert_eq!(response.json["username"], "alice");
}

// ----- the session middleware ----------------------------------------------

#[tokio::test]
async fn game_routes_require_a_session_cookie() {
    let app = TestApp::new(true).await;

    let response = app.get("/gameapi/start").await;

    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.error(), "not logged in");
    assert!(response.set_cookie().is_none());
}

#[tokio::test]
async fn game_routes_reject_a_malformed_token() {
    let app = TestApp::new(true).await;

    let response = app.get_as("/gameapi/start", "yatzy_session=short").await;

    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.error(), "not logged in");
    assert!(response.set_cookie().is_none());
}

#[tokio::test]
async fn game_routes_reject_an_unknown_token_and_clear_the_cookie() {
    let app = TestApp::new(true).await;

    let response = app
        .get_as("/gameapi/start", "yatzy_session=this-token-does-not-exist")
        .await;

    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.error(), "session expired");

    let cookie = response.set_cookie().expect("the cookie is cleared");
    assert!(cookie.starts_with("yatzy_session=;"));
    assert!(cookie.contains("Max-Age=-1"));
}

#[tokio::test]
async fn game_routes_reject_an_expired_session_and_delete_it() {
    let app = TestApp::new(true).await;
    let id = app.create_allowed_user("alice", PASSWORD).await;
    let cookie = app
        .insert_session(id, "expired-token-that-is-long-enough", -1)
        .await;

    let response = app.get_as("/gameapi/start", &cookie).await;

    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.error(), "session expired");
    assert_eq!(app.session_count().await, 0);
}

#[tokio::test]
async fn game_routes_reject_users_who_are_not_allowed() {
    let app = TestApp::new(false).await;
    let response = app
        .post_json("/api/register", credentials("alice", PASSWORD))
        .await;
    let cookie = response.session_cookie().unwrap();

    let response = app.get_as("/gameapi/start", &cookie).await;

    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(response.error(), "account not allowed");
}

#[tokio::test]
async fn allowed_users_pass_the_session_middleware() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app.get_as("/gameapi/start", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
}

#[tokio::test]
async fn a_session_is_valid_until_its_expiry_time() {
    let app = TestApp::new(true).await;
    let id = app.create_allowed_user("alice", PASSWORD).await;
    let cookie = app
        .insert_session(id, "almost-expired-token-long-enough", 60)
        .await;

    let response = app.get_as("/gameapi/start", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(app.session_count().await, 1);

    app.expire_session("almost-expired-token-long-enough").await;
    let response = app.get_as("/gameapi/start", &cookie).await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(app.session_count().await, 0);
}
