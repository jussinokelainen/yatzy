use axum::http::StatusCode;
use chrono::NaiveDate;

use crate::dbapi;
use crate::test_support::TestApp;

const PASSWORD: &str = "correct horse battery";

async fn insert_game(app: &TestApp, user_id: i64, score: i32, seconds_ago: i64) {
    let mut scores = [0; 15];
    scores[13] = score;
    app.insert_finished_game(user_id, scores, Some(score), seconds_ago)
        .await;
}

// ----- top scores -----------------------------------------------------------

#[tokio::test]
async fn top_scores_are_empty_without_finished_games() {
    let app = TestApp::new(true).await;

    let response = app.get("/api/leaderboard/topscores").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(response.json["result"], serde_json::json!([]));
}

#[tokio::test]
async fn top_scores_are_sorted_and_only_include_finished_games() {
    let app = TestApp::new(true).await;
    let alice = app.create_allowed_user("alice", PASSWORD).await;
    let bob = app.create_allowed_user("bob", PASSWORD).await;

    insert_game(&app, alice, 10, 300).await;
    insert_game(&app, bob, 42, 200).await;
    insert_game(&app, alice, 25, 100).await;

    // An ongoing game must not show up
    dbapi::create_active_game(&app.state, bob).await.unwrap();

    let response = app.get("/api/leaderboard/topscores").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);

    let result = response.json["result"].as_array().unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0]["name"], "bob");
    assert_eq!(result[0]["score"], 42);
    assert_eq!(result[1]["name"], "alice");
    assert_eq!(result[1]["score"], 25);
    assert_eq!(result[2]["name"], "alice");
    assert_eq!(result[2]["score"], 10);

    for entry in result {
        let time = entry["time"].as_str().unwrap();
        assert!(
            NaiveDate::parse_from_str(time, "%d-%m-%Y").is_ok(),
            "unexpected date format: {time}"
        );
    }
}

#[tokio::test]
async fn top_scores_return_at_most_twenty_games() {
    let app = TestApp::new(true).await;
    let alice = app.create_allowed_user("alice", PASSWORD).await;

    for score in 0..25 {
        insert_game(&app, alice, score, i64::from(score)).await;
    }

    let response = app.get("/api/leaderboard/topscores").await;
    let result = response.json["result"].as_array().unwrap();

    assert_eq!(result.len(), 20);
    assert_eq!(result[0]["score"], 24);
    assert_eq!(result[19]["score"], 5);
}

#[tokio::test]
async fn top_scores_map_a_missing_total_to_zero() {
    let app = TestApp::new(true).await;
    let alice = app.create_allowed_user("alice", PASSWORD).await;

    app.insert_finished_game(alice, [0; 15], None, 10).await;

    let response = app.get("/api/leaderboard/topscores").await;
    let result = response.json["result"].as_array().unwrap();

    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["score"], 0);
    assert_eq!(result[0]["name"], "alice");
}

#[tokio::test]
async fn top_scores_can_be_filtered_by_period() {
    const DAY: i64 = 24 * 60 * 60;

    let app = TestApp::new(true).await;
    let alice = app.create_allowed_user("alice", PASSWORD).await;

    insert_game(&app, alice, 10, 60 * 60).await;
    insert_game(&app, alice, 20, 3 * DAY).await;
    insert_game(&app, alice, 30, 10 * DAY).await;
    insert_game(&app, alice, 40, 40 * DAY).await;

    for (query, expected) in [
        ("", 4),
        ("?period=all", 4),
        ("?period=month", 3),
        ("?period=week", 2),
        ("?period=24h", 1),
        ("?period=day", 1),
    ] {
        let response = app.get(&format!("/api/leaderboard/topscores{query}")).await;

        assert_eq!(response.status, StatusCode::OK, "query {query}");
        assert_eq!(response.json["success"], true, "query {query}");
        assert_eq!(
            response.json["result"].as_array().unwrap().len(),
            expected,
            "query {query}"
        );
    }

    let response = app.get("/api/leaderboard/topscores?period=week").await;
    let result = response.json["result"].as_array().unwrap();
    assert_eq!(result[0]["score"], 20);
    assert_eq!(result[1]["score"], 10);
}

#[tokio::test]
async fn top_scores_reject_an_unknown_period() {
    let app = TestApp::new(true).await;

    let response = app.get("/api/leaderboard/topscores?period=year").await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "invalid leaderboard period");
}

// ----- user stats -----------------------------------------------------------

#[tokio::test]
async fn user_stats_are_empty_without_finished_games() {
    let app = TestApp::new(true).await;

    let response = app.get("/api/leaderboard/userstats").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(response.json["result"], serde_json::json!([]));
}

#[tokio::test]
async fn user_stats_group_games_by_user() {
    let app = TestApp::new(true).await;
    let alice = app.create_allowed_user("alice", PASSWORD).await;
    let bob = app.create_allowed_user("bob", PASSWORD).await;
    let carol = app.create_allowed_user("carol", PASSWORD).await;

    insert_game(&app, alice, 10, 500).await;
    insert_game(&app, alice, 40, 400).await;
    insert_game(&app, alice, 20, 300).await;
    insert_game(&app, bob, 30, 200).await;
    insert_game(&app, bob, 50, 100).await;

    // Carol has no finished games, and an active game must not count
    dbapi::create_active_game(&app.state, carol).await.unwrap();
    dbapi::create_active_game(&app.state, alice).await.unwrap();

    let response = app.get("/api/leaderboard/userstats").await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);

    let result = response.json["result"].as_array().unwrap();
    assert_eq!(result.len(), 2);

    assert_eq!(result[0]["name"], "bob");
    assert_eq!(result[0]["score"], 50);
    assert_eq!(result[0]["count"], 2);

    assert_eq!(result[1]["name"], "alice");
    assert_eq!(result[1]["score"], 40);
    assert_eq!(result[1]["count"], 3);
}

#[tokio::test]
async fn user_stats_can_be_filtered_by_period() {
    const DAY: i64 = 24 * 60 * 60;

    let app = TestApp::new(true).await;
    let alice = app.create_allowed_user("alice", PASSWORD).await;
    let bob = app.create_allowed_user("bob", PASSWORD).await;

    insert_game(&app, alice, 100, 60 * 60).await;
    insert_game(&app, alice, 50, 10 * DAY).await;
    insert_game(&app, alice, 80, 40 * DAY).await;
    insert_game(&app, bob, 90, 40 * DAY).await;

    let result = |response: &crate::test_support::TestResponse| {
        response.json["result"].as_array().unwrap().clone()
    };

    let response = app.get("/api/leaderboard/userstats").await;
    let all = result(&response);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0]["name"], "alice");
    assert_eq!(all[0]["score"], 100);
    assert_eq!(all[0]["count"], 3);

    let response = app.get("/api/leaderboard/userstats?period=month").await;
    let month = result(&response);
    assert_eq!(month.len(), 1);
    assert_eq!(month[0]["name"], "alice");
    assert_eq!(month[0]["score"], 100);
    assert_eq!(month[0]["count"], 2);

    let response = app.get("/api/leaderboard/userstats?period=week").await;
    let week = result(&response);
    assert_eq!(week.len(), 1);
    assert_eq!(week[0]["name"], "alice");
    assert_eq!(week[0]["count"], 1);

    let response = app.get("/api/leaderboard/userstats?period=24h").await;
    let day = result(&response);
    assert_eq!(day.len(), 1);
    assert_eq!(day[0]["name"], "alice");
    assert_eq!(day[0]["count"], 1);
}

#[tokio::test]
async fn user_stats_reject_an_unknown_period() {
    let app = TestApp::new(true).await;

    let response = app.get("/api/leaderboard/userstats?period=year").await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "invalid leaderboard period");
}

#[tokio::test]
async fn user_stats_map_a_missing_best_score_to_zero() {
    let app = TestApp::new(true).await;
    let alice = app.create_allowed_user("alice", PASSWORD).await;

    app.insert_finished_game(alice, [0; 15], None, 10).await;

    let response = app.get("/api/leaderboard/userstats").await;
    let result = response.json["result"].as_array().unwrap();

    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["name"], "alice");
    assert_eq!(result[0]["score"], 0);
    assert_eq!(result[0]["count"], 1);
}
