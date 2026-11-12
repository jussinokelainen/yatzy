use axum::body::Bytes;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use serde_json::json;

use crate::dbapi::{self, AuthenticateError, CreateUserError};
use crate::test_support::{TestApp, TestResponse};
use crate::userdata::{GameData, UserInfo};

const PASSWORD: &str = "correct horse battery";

fn user() -> UserInfo {
    UserInfo {
        id: 1,
        username: "alice".to_string(),
        allowed: true,
    }
}

// ----- validation before touching the database ----------------------------

#[tokio::test]
async fn create_user_validates_the_input_before_using_the_database() {
    let app = TestApp::without_database();

    for (username, password) in [
        ("ab", PASSWORD),
        (&"a".repeat(33), PASSWORD),
        ("alice", "short"),
        ("alice", &"p".repeat(73)),
    ] {
        let result = dbapi::create_user(&app.state, username, password).await;
        assert!(
            matches!(result, Err(CreateUserError::InvalidInput)),
            "accepted username {username:?} with a {}-character password",
            password.len()
        );
    }
}

// ----- database errors ------------------------------------------------------

#[tokio::test]
async fn db_helpers_report_a_broken_connection() {
    let app = TestApp::without_database();
    let game = GameData {
        user_id: 1,
        ..GameData::default()
    };

    assert!(dbapi::create_active_game(&app.state, 1).await.is_err());
    assert!(dbapi::load_active_game(&app.state, 1).await.is_err());
    assert!(
        dbapi::load_latest_finished_game(&app.state, 1)
            .await
            .is_err()
    );
    assert!(dbapi::save_game(&app.state, &game).await.is_err());
    assert!(dbapi::set_dice_lock(&app.state, 1, 0, true).await.is_err());
    assert!(dbapi::delete_active_game(&app.state, 1).await.is_err());
    assert!(dbapi::finish_game(&app.state, 1, 0).await.is_err());
    assert!(matches!(
        dbapi::authenticate_user(&app.state, "alice", PASSWORD).await,
        Err(AuthenticateError::Other(_))
    ));
}

#[tokio::test]
async fn routes_report_database_errors() {
    let app = TestApp::without_database();

    let response = app.get("/api/leaderboard/topscores").await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not load top scores");

    let response = app.get("/api/leaderboard/userstats").await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not load user stats");

    let response = app
        .post_json(
            "/api/register",
            json!({ "username": "alice", "password": PASSWORD }),
        )
        .await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not create account");

    let response = app
        .post_json(
            "/api/login",
            json!({ "username": "alice", "password": PASSWORD }),
        )
        .await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not log in");

    // Without a reachable database, a session can not be validated
    let response = app
        .get_as(
            "/gameapi/start",
            "yatzy_session=a-token-that-is-long-enough",
        )
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.error(), "session expired");

    let response = app
        .get_as("/api/me", "yatzy_session=a-token-that-is-long-enough")
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["logged_in"], false);

    // Logging out still succeeds even if the session can not be deleted
    let response = app
        .post_as("/api/logout", "yatzy_session=a-token-that-is-long-enough")
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
}

#[tokio::test]
async fn game_handlers_report_database_errors() {
    let app = TestApp::without_database();

    let response =
        crate::getrequests::start_game(State(app.state.clone()), Extension(user())).await;
    let response = TestResponse::from_response(response).await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not start a game");

    let response =
        crate::postrequests::roll_dice(State(app.state.clone()), Extension(user())).await;
    let response = TestResponse::from_response(response).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game in progress");

    let response =
        crate::getrequests::get_game_stats(State(app.state.clone()), Extension(user())).await;
    let response = TestResponse::from_response(response).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game found");

    let response =
        crate::postrequests::restart_game(State(app.state.clone()), Extension(user())).await;
    let response = TestResponse::from_response(response).await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not reset game");

    let response = crate::postrequests::lock_dice(
        State(app.state.clone()),
        Extension(user()),
        Path("0".to_string()),
        Bytes::from_static(br#"{"locked":true}"#),
    )
    .await;
    let response = TestResponse::from_response(response).await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not save game");

    let response = crate::postrequests::select_item(
        State(app.state.clone()),
        Extension(user()),
        Path("one".to_string()),
    )
    .await;
    let response = TestResponse::from_response(response).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game in progress");
}

// ----- normal database behaviour -------------------------------------------

#[tokio::test]
async fn creating_an_active_game_is_idempotent() {
    let app = TestApp::new(true).await;
    let (user_id, _) = app.logged_in_user("alice", PASSWORD).await;

    let first = dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    let second = dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();

    assert_eq!(first.id, second.id);
    assert_eq!(first.user_id, user_id);
    assert_eq!(first.scores, [0; 15]);
    assert_eq!(first.clicked, [false; 15]);
    assert_eq!(app.game_count("in_progress").await, 1);
}

#[tokio::test]
async fn loading_a_missing_active_or_finished_game_returns_none() {
    let app = TestApp::new(true).await;
    let (user_id, _) = app.logged_in_user("alice", PASSWORD).await;

    assert!(
        dbapi::load_active_game(&app.state, user_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        dbapi::load_latest_finished_game(&app.state, user_id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn saving_a_game_twice_updates_the_same_row() {
    let app = TestApp::new(true).await;
    let (user_id, _) = app.logged_in_user("alice", PASSWORD).await;

    let mut game = dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    let id = dbapi::save_game(&app.state, &game).await.unwrap();

    game.scores[0] = 5;
    game.clicked[0] = true;
    game.roll_count = 3;
    let second_id = dbapi::save_game(&app.state, &game).await.unwrap();

    assert_eq!(id, second_id);
    assert_eq!(app.game_count("in_progress").await, 1);

    let loaded = dbapi::load_active_game(&app.state, user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded.scores[0], 5);
    assert_eq!(loaded.roll_count, 3);
}

#[tokio::test]
async fn setting_a_dice_lock_requires_an_active_game() {
    let app = TestApp::new(true).await;
    let (user_id, _) = app.logged_in_user("alice", PASSWORD).await;

    assert!(
        dbapi::set_dice_lock(&app.state, user_id, 0, true)
            .await
            .unwrap()
            .is_none()
    );

    dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    let locked = dbapi::set_dice_lock(&app.state, user_id, 3, true)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(locked, [false, false, false, true, false]);
}

#[tokio::test]
async fn deleting_only_removes_the_active_game() {
    let app = TestApp::new(true).await;
    let (user_id, _) = app.logged_in_user("alice", PASSWORD).await;

    dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    dbapi::finish_game(&app.state, user_id, 0).await.unwrap();
    dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();

    dbapi::delete_active_game(&app.state, user_id)
        .await
        .unwrap();

    assert_eq!(app.game_count("in_progress").await, 0);
    assert_eq!(app.game_count("finished").await, 1);

    // Deleting again is not an error
    dbapi::delete_active_game(&app.state, user_id)
        .await
        .unwrap();
}

#[tokio::test]
async fn finishing_a_game_stores_the_score_and_finish_time() {
    let app = TestApp::new(true).await;
    let (user_id, _) = app.logged_in_user("alice", PASSWORD).await;

    dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    dbapi::finish_game(&app.state, user_id, 123).await.unwrap();

    let client = app.db().await;
    let row = client
        .query_one(
            "SELECT status, total_score, finished_at
             FROM games WHERE user_id = $1",
            &[&user_id],
        )
        .await
        .unwrap();

    assert_eq!(row.get::<_, String>(0), "finished");
    assert_eq!(row.get::<_, i32>(1), 123);
    assert!(
        row.get::<_, Option<chrono::DateTime<chrono::Utc>>>(2)
            .is_some()
    );

    assert!(
        dbapi::load_active_game(&app.state, user_id)
            .await
            .unwrap()
            .is_none()
    );
    let finished = dbapi::load_latest_finished_game(&app.state, user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(finished.user_id, user_id);
}

// ----- errors raised by the database after validation -----------------------

async fn install_failure_trigger(app: &TestApp, sql: &str) {
    app.db()
        .await
        .batch_execute(sql)
        .await
        .expect("could not install the test trigger");
}

fn function_and_trigger(name: &str, event: &str, table: &str) -> String {
    format!(
        "CREATE FUNCTION {name}() RETURNS trigger AS $$
         BEGIN
             RAISE EXCEPTION '{name}';
         END;
         $$ LANGUAGE plpgsql;
         CREATE TRIGGER {name} {event} ON {table}
         FOR EACH ROW EXECUTE FUNCTION {name}();"
    )
}

#[tokio::test]
async fn register_reports_a_failure_to_create_the_session() {
    let app = TestApp::new(true).await;
    install_failure_trigger(
        &app,
        &function_and_trigger("fail_session_insert", "BEFORE INSERT", "sessions"),
    )
    .await;

    let response = app
        .post_json(
            "/api/register",
            json!({ "username": "alice", "password": PASSWORD }),
        )
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not create session");

    // The account itself was created before the session failed
    assert_eq!(app.scalar_i64("SELECT count(*) FROM users").await, 1);
    assert_eq!(app.session_count().await, 0);
}

#[tokio::test]
async fn login_reports_a_failure_to_create_the_session() {
    let app = TestApp::new(true).await;
    app.create_allowed_user("alice", PASSWORD).await;
    install_failure_trigger(
        &app,
        &function_and_trigger("fail_session_insert", "BEFORE INSERT", "sessions"),
    )
    .await;

    let response = app
        .post_json(
            "/api/login",
            json!({ "username": "alice", "password": PASSWORD }),
        )
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not create session");
}

#[tokio::test]
async fn register_reports_other_database_errors() {
    let app = TestApp::new(true).await;
    install_failure_trigger(
        &app,
        &function_and_trigger("fail_user_insert", "BEFORE INSERT", "users"),
    )
    .await;

    let response = app
        .post_json(
            "/api/register",
            json!({ "username": "alice", "password": PASSWORD }),
        )
        .await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not create account");
}

#[tokio::test]
async fn rolling_reports_a_save_error() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;
    install_failure_trigger(
        &app,
        &function_and_trigger("fail_game_update", "BEFORE UPDATE", "games"),
    )
    .await;

    let response = app.post_as("/gameapi/rolldice", &cookie).await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not save game");
}

#[tokio::test]
async fn selecting_an_item_reports_a_save_error() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;
    install_failure_trigger(
        &app,
        &function_and_trigger("fail_game_update", "BEFORE UPDATE", "games"),
    )
    .await;

    let response = app.post_as("/gameapi/selectitem/one", &cookie).await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not save game");
}

#[tokio::test]
async fn selecting_the_last_item_reports_a_finish_error() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    // Fourteen items are already selected, only quintuples is left
    let mut clicked = [true; 15];
    clicked[14] = false;
    let scores: Vec<Option<i32>> = clicked.iter().map(|clicked| clicked.then_some(0)).collect();
    app.db()
        .await
        .execute(
            "UPDATE games SET scores = $1, turn_count = 14
             WHERE user_id = $2 AND status = 'in_progress'",
            &[&scores, &user_id],
        )
        .await
        .unwrap();

    install_failure_trigger(
        &app,
        "CREATE FUNCTION fail_game_finish() RETURNS trigger AS $$
         BEGIN
             RAISE EXCEPTION 'finish failed';
         END;
         $$ LANGUAGE plpgsql;
         CREATE TRIGGER fail_game_finish BEFORE UPDATE ON games
         FOR EACH ROW WHEN (NEW.status = 'finished')
         EXECUTE FUNCTION fail_game_finish();",
    )
    .await;

    let response = app.post_as("/gameapi/selectitem/quintuples", &cookie).await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not finish game");

    // The item was saved before finishing failed
    let row = app
        .db()
        .await
        .query_one(
            "SELECT status, turn_count, scores FROM games WHERE user_id = $1",
            &[&user_id],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "in_progress");
    assert_eq!(row.get::<_, i32>(1), 15);
    let scores: Vec<Option<i32>> = row.get(2);
    assert!(scores.iter().all(Option::is_some));
}

#[tokio::test]
async fn restarting_reports_a_delete_error() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;
    install_failure_trigger(
        &app,
        &function_and_trigger("fail_game_delete", "BEFORE DELETE", "games"),
    )
    .await;

    let response = app.post_as("/gameapi/restart", &cookie).await;

    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.error(), "could not reset game");
}

#[tokio::test]
async fn the_latest_finished_game_is_loaded_by_finish_time() {
    let app = TestApp::new(true).await;
    let (user_id, _) = app.logged_in_user("alice", PASSWORD).await;

    let mut old = [0; 15];
    old[0] = 1;
    let mut new = [0; 15];
    new[0] = 9;

    app.insert_finished_game(user_id, old, Some(1), 1000).await;
    app.insert_finished_game(user_id, new, Some(9), 10).await;

    let game = dbapi::load_latest_finished_game(&app.state, user_id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(game.scores[0], 9);
    assert!(game.clicked[0]);
}
