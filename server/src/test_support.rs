/// Helpers shared by the HTTP level tests. They build the real router with a
/// real database connection. Every test gets its own postgres schema, so tests
/// can run in parallel and never see each other's data.
//
/// By default the tests use the database described by the .env file (or the
/// DATABASE_* variables) on localhost. `server/test.sh` starts a throwaway
/// postgres container and points the tests at it with TEST_DATABASE_URL.
use std::fs;
use std::path::Path;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_postgres::{Config, NoTls};
use tower::ServiceExt;

use crate::{AppState, router};

const INIT_SQL: &str = include_str!("../../postgres/init.sql");

static SCHEMA_COUNTER: AtomicU64 = AtomicU64::new(0);
static LOAD_ENV: Once = Once::new();
static FRONTEND_FIXTURE: Once = Once::new();

pub struct TestApp {
    pub router: Router,
    pub state: AppState,
    #[allow(dead_code)]
    pub schema: String,
}

impl TestApp {
    /// Builds the application with a fresh database schema. New accounts are
    /// allowed to play when `allow_new_users` is true.
    pub async fn new(allow_new_users: bool) -> Self {
        Self::with_config(base_config(), allow_new_users).await
    }

    /// Builds an application whose database can not be reached. Used to test
    /// the error branches of the request handlers.
    pub fn without_database() -> Self {
        let mut config = Config::new();
        config.host("127.0.0.1");
        config.port(1);
        config.user("nobody");
        config.dbname("nothing");
        config.connect_timeout(Duration::from_millis(250));

        Self::from_pool(pool_from(config), true, String::new())
    }

    async fn with_config(admin: Config, allow_new_users: bool) -> Self {
        let schema = format!(
            "test_{}_{}",
            std::process::id(),
            SCHEMA_COUNTER.fetch_add(1, Ordering::Relaxed)
        );

        let (client, connection) = admin.connect(NoTls).await.unwrap_or_else(|err| {
            panic!(
                "could not connect to the test database: {err}\n\
                 Start one with `./test.sh`, or set TEST_DATABASE_URL to a postgres database."
            )
        });

        let connection_task = tokio::spawn(async move {
            let _ = connection.await;
        });

        client
            .batch_execute(&format!("CREATE SCHEMA {schema}"))
            .await
            .expect("could not create the test schema");
        client
            .batch_execute(&format!("SET search_path TO {schema}"))
            .await
            .expect("could not select the test schema");
        client
            .batch_execute(INIT_SQL)
            .await
            .expect("could not create the test tables");

        drop(client);
        let _ = connection_task.await;

        let mut config = admin.clone();
        config.options(&format!("-c search_path={schema}"));

        Self::from_pool(pool_from(config), allow_new_users, schema)
    }

    fn from_pool(pool: Pool, allow_new_users: bool, schema: String) -> Self {
        let state = AppState {
            pool,
            allow_new_users,
        };

        Self {
            router: router(state.clone()),
            state,
            schema,
        }
    }

    // ----- sending requests -------------------------------------------------

    pub async fn send(
        &self,
        method: Method,
        uri: &str,
        cookie: Option<&str>,
        extra_headers: &[(&str, &str)],
        body: Body,
    ) -> TestResponse {
        let mut builder = Request::builder().method(method).uri(uri);

        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        for (name, value) in extra_headers {
            builder = builder.header(*name, *value);
        }

        let request = builder.body(body).expect("could not build the request");
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("the router returned an error");

        TestResponse::from_response(response).await
    }

    pub async fn get(&self, uri: &str) -> TestResponse {
        self.send(Method::GET, uri, None, &[], Body::empty()).await
    }

    pub async fn get_as(&self, uri: &str, cookie: &str) -> TestResponse {
        self.send(Method::GET, uri, Some(cookie), &[], Body::empty())
            .await
    }

    pub async fn post_json(&self, uri: &str, body: Value) -> TestResponse {
        self.send(
            Method::POST,
            uri,
            None,
            &[("content-type", "application/json")],
            Body::from(body.to_string()),
        )
        .await
    }

    pub async fn post_json_as(&self, uri: &str, body: Value, cookie: &str) -> TestResponse {
        self.send(
            Method::POST,
            uri,
            Some(cookie),
            &[("content-type", "application/json")],
            Body::from(body.to_string()),
        )
        .await
    }

    pub async fn post_json_with_headers(
        &self,
        uri: &str,
        body: Value,
        headers: &[(&str, &str)],
    ) -> TestResponse {
        let mut all_headers = vec![("content-type", "application/json")];
        all_headers.extend_from_slice(headers);
        self.send(
            Method::POST,
            uri,
            None,
            &all_headers,
            Body::from(body.to_string()),
        )
        .await
    }

    pub async fn post_raw(&self, uri: &str, body: &str) -> TestResponse {
        self.send(
            Method::POST,
            uri,
            None,
            &[("content-type", "application/json")],
            Body::from(body.to_string()),
        )
        .await
    }

    pub async fn post_as(&self, uri: &str, cookie: &str) -> TestResponse {
        self.send(Method::POST, uri, Some(cookie), &[], Body::empty())
            .await
    }

    pub async fn head(&self, uri: &str) -> TestResponse {
        self.send(Method::HEAD, uri, None, &[], Body::empty()).await
    }

    // ----- database helpers -------------------------------------------------

    pub async fn db(&self) -> deadpool_postgres::Object {
        self.state
            .pool
            .get()
            .await
            .expect("could not get a database connection")
    }

    /// Creates a user directly through the normal db layer and then sets the
    /// allowed flag, so tests do not have to go through the registration route.
    pub async fn create_allowed_user(&self, username: &str, password: &str) -> i64 {
        let id = crate::dbapi::create_user(&self.state, username, password)
            .await
            .expect("could not create the test user");

        let client = self.db().await;
        client
            .execute("UPDATE users SET allowed = true WHERE id = $1", &[&id])
            .await
            .expect("could not allow the test user");

        id
    }

    /// Registers and logs in a user, returning the id and the cookie header
    /// that can be sent with game requests.
    pub async fn logged_in_user(&self, username: &str, password: &str) -> (i64, String) {
        let response = self
            .post_json(
                "/api/register",
                serde_json::json!({ "username": username, "password": password }),
            )
            .await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "registration failed: {}",
            response.body_text()
        );

        let id = {
            let client = self.db().await;
            client
                .query_one("SELECT id FROM users WHERE username = $1", &[&username])
                .await
                .expect("could not find the registered user")
                .get(0)
        };

        self.set_allowed(id, true).await;
        let cookie = self.login_cookie(username, password).await;
        (id, cookie)
    }

    pub async fn set_allowed(&self, user_id: i64, allowed: bool) {
        let client = self.db().await;
        client
            .execute(
                "UPDATE users SET allowed = $1 WHERE id = $2",
                &[&allowed, &user_id],
            )
            .await
            .expect("could not change the allowed flag");
    }

    pub async fn login_cookie(&self, username: &str, password: &str) -> String {
        let response = self
            .post_json(
                "/api/login",
                serde_json::json!({ "username": username, "password": password }),
            )
            .await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "login failed: {}",
            response.body_text()
        );

        response
            .session_cookie()
            .expect("a successful login sets the session cookie")
    }

    /// Inserts a session for a known token. Returns the cookie header value
    /// that carries the token.
    pub async fn insert_session(
        &self,
        user_id: i64,
        token: &str,
        expires_in_seconds: i64,
    ) -> String {
        let client = self.db().await;
        client
            .execute(
                "INSERT INTO sessions (token_hash, user_id, expires_at)
                 VALUES ($1, $2, now() + $3::bigint * interval '1 second')",
                &[&hash_token(token), &user_id, &expires_in_seconds],
            )
            .await
            .expect("could not insert the session");

        format!("yatzy_session={token}")
    }

    pub async fn expire_session(&self, token: &str) {
        let client = self.db().await;
        client
            .execute(
                "UPDATE sessions SET expires_at = now() - interval '1 second'
                 WHERE token_hash = $1",
                &[&hash_token(token)],
            )
            .await
            .expect("could not expire the session");
    }

    pub async fn session_count(&self) -> i64 {
        self.scalar_i64("SELECT count(*) FROM sessions").await
    }

    pub async fn game_count(&self, status: &str) -> i64 {
        let client = self.db().await;
        client
            .query_one("SELECT count(*) FROM games WHERE status = $1", &[&status])
            .await
            .expect("could not count games")
            .get(0)
    }

    /// Inserts an already finished game, mostly used by the leaderboard tests
    /// so they do not have to play fifteen rounds.
    pub async fn insert_finished_game(
        &self,
        user_id: i64,
        scores: [i32; 15],
        total_score: Option<i32>,
        finished_seconds_ago: i64,
    ) -> i64 {
        let scores: Vec<Option<i32>> = scores.iter().copied().map(Some).collect();
        let client = self.db().await;
        client
            .query_one(
                "INSERT INTO games (
                    user_id, status, scores, dice, dice_locked, turn_count,
                    roll_count, total_score, started_at, finished_at
                 )
                 VALUES (
                    $1, 'finished', $2, '{0,0,0,0,0}', '{f,f,f,f,f}', 15,
                    0, $3, now() - $4::bigint * interval '1 second',
                    now() - $4::bigint * interval '1 second'
                 )
                 RETURNING id",
                &[&user_id, &scores, &total_score, &finished_seconds_ago],
            )
            .await
            .expect("could not insert the finished game")
            .get(0)
    }

    pub async fn scalar_i64(&self, sql: &str) -> i64 {
        let client = self.db().await;
        client
            .query_one(sql, &[])
            .await
            .unwrap_or_else(|err| panic!("query failed: {sql}: {err}"))
            .get(0)
    }
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
    pub json: Value,
}

impl TestResponse {
    pub async fn from_response(response: axum::response::Response) -> Self {
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("could not read the response body");

        let json = serde_json::from_slice(&body).unwrap_or(Value::Null);

        Self {
            status,
            headers,
            body,
            json,
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    pub fn set_cookie(&self) -> Option<&str> {
        self.header("set-cookie")
    }

    /// Returns the session cookie as a Cookie header value, e.g.
    /// "yatzy_session=abc".
    pub fn session_cookie(&self) -> Option<String> {
        for value in self.headers.get_all(header::SET_COOKIE) {
            let Ok(value) = value.to_str() else {
                continue;
            };

            let first = value.split(';').next().unwrap_or("").trim();
            if first.starts_with("yatzy_session=") {
                return Some(first.to_string());
            }
        }

        None
    }

    pub fn token(&self) -> Option<String> {
        self.session_cookie()
            .and_then(|cookie| cookie.split_once('=').map(|(_, token)| token.to_string()))
    }

    pub fn error(&self) -> String {
        self.json
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Creates the minimal frontend build the static file tests need. When the
/// tests are started from the repository root the real build is already there.
pub fn ensure_frontend_fixture() {
    FRONTEND_FIXTURE.call_once(|| {
        let dist = Path::new("web/dist");
        fs::create_dir_all(dist).expect("could not create web/dist for the tests");

        let index = dist.join("index.html");
        if !index.exists() {
            fs::write(
                index,
                "<!doctype html><html><body><div id=\"root\"></div></body></html>",
            )
            .expect("could not write the test index.html");
        }

        fs::write(
            dist.join("test-asset.txt"),
            "static asset from the test fixture",
        )
        .expect("could not write the test asset");
    });
}

fn pool_from(config: Config) -> Pool {
    let manager = Manager::from_config(
        config,
        NoTls,
        ManagerConfig {
            recycling_method: RecyclingMethod::Fast,
        },
    );

    Pool::builder(manager)
        .max_size(8)
        .build()
        .expect("could not build the test connection pool")
}

fn base_config() -> Config {
    if let Ok(url) = std::env::var("TEST_DATABASE_URL") {
        let mut config: Config = url
            .parse()
            .unwrap_or_else(|err| panic!("invalid TEST_DATABASE_URL: {err}"));
        config.connect_timeout(Duration::from_secs(10));
        return config;
    }

    LOAD_ENV.call_once(|| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env");
        let _ = dotenvy::from_path(path);
    });

    let mut config = Config::new();
    config.host(std::env::var("TEST_DATABASE_HOST").unwrap_or_else(|_| "localhost".to_string()));
    config.port(
        std::env::var("TEST_DATABASE_PORT")
            .ok()
            .and_then(|port| port.parse().ok())
            .unwrap_or(5432),
    );
    config.user(
        std::env::var("TEST_DATABASE_USER")
            .or_else(|_| std::env::var("DATABASE_USER"))
            .unwrap_or_else(|_| "postgres".to_string()),
    );
    if let Ok(password) =
        std::env::var("TEST_DATABASE_PASSWORD").or_else(|_| std::env::var("DATABASE_PASSWORD"))
    {
        config.password(password);
    }
    config.dbname(
        std::env::var("TEST_DATABASE_NAME")
            .or_else(|_| std::env::var("DATABASE_NAME"))
            .unwrap_or_else(|_| "postgres".to_string()),
    );
    config.connect_timeout(Duration::from_secs(10));

    config
}
