use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::dbapi;
use crate::test_support::TestApp;
use crate::userdata::{DiceData, GameData};

const PASSWORD: &str = "correct horse battery";
const ITEMS: [&str; 15] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "pair",
    "doublepair",
    "triples",
    "quadruples",
    "smallstraight",
    "bigstraight",
    "fullhouse",
    "mixed",
    "quintuples",
];

async fn load_game(app: &TestApp, user_id: i64) -> GameData {
    dbapi::load_active_game(&app.state, user_id)
        .await
        .expect("could not load the active game")
        .expect("the user has no active game")
}

async fn seed_dice(app: &TestApp, user_id: i64, values: [i32; 5], locked: [bool; 5]) {
    let client = app.db().await;
    client
        .execute(
            "UPDATE games
             SET dice = $1, dice_locked = $2
             WHERE user_id = $3 AND status = 'in_progress'",
            &[&values.to_vec(), &locked.to_vec(), &user_id],
        )
        .await
        .expect("could not seed the dice");
}

async fn seed_scores(app: &TestApp, user_id: i64, scores: [i32; 15], clicked: [bool; 15]) {
    let scores: Vec<Option<i32>> = clicked
        .iter()
        .zip(scores.iter())
        .map(|(&clicked, &score)| clicked.then_some(score))
        .collect();
    let rounds = clicked.iter().filter(|clicked| **clicked).count() as i32;

    let client = app.db().await;
    client
        .execute(
            "UPDATE games SET scores = $1, turn_count = $2
             WHERE user_id = $3 AND status = 'in_progress'",
            &[&scores, &rounds, &user_id],
        )
        .await
        .expect("could not seed the scores");
}

fn values_from(response: &Value) -> Vec<i64> {
    response["values"]
        .as_array()
        .expect("values is an array")
        .iter()
        .map(|value| value.as_i64().unwrap())
        .collect()
}

// ----- starting a game ------------------------------------------------------

#[tokio::test]
async fn start_creates_a_fresh_game() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app.get_as("/gameapi/start", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(response.json["clickedarray"], json!(vec![false; 15]));
    assert_eq!(response.json["scorearray"], json!(vec![0; 15]));
    assert_eq!(response.json["dice"], json!(vec![0; 5]));
    assert_eq!(response.json["locked"], json!(vec![false; 5]));
    assert_eq!(response.json["roll_count"], 0);
    assert_eq!(response.json["total"], 0);
    assert_eq!(response.json["subtotal"], 0);
    assert_eq!(app.game_count("in_progress").await, 1);
}

#[tokio::test]
async fn start_returns_the_existing_game_instead_of_creating_another() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let first = app.get_as("/gameapi/start", &cookie).await;
    assert_eq!(first.status, StatusCode::OK);

    seed_dice(
        &app,
        user_id,
        [1, 2, 3, 4, 5],
        [true, false, false, true, false],
    )
    .await;
    let game_id = app
        .scalar_i64("SELECT id FROM games WHERE status = 'in_progress'")
        .await;

    let second = app.get_as("/gameapi/start", &cookie).await;

    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.json["dice"], json!([1, 2, 3, 4, 5]));
    assert_eq!(
        second.json["locked"],
        json!([true, false, false, true, false])
    );
    assert_eq!(app.game_count("in_progress").await, 1);
    assert_eq!(
        app.scalar_i64("SELECT id FROM games WHERE status = 'in_progress'")
            .await,
        game_id
    );
}

#[tokio::test]
async fn start_after_restart_creates_a_new_empty_game() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;

    app.get_as("/gameapi/start", &cookie).await;
    seed_dice(&app, user_id, [6; 5], [true; 5]).await;
    app.post_as("/gameapi/restart", &cookie).await;

    let response = app.get_as("/gameapi/start", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["dice"], json!(vec![0; 5]));
    assert_eq!(response.json["locked"], json!(vec![false; 5]));
    assert_eq!(app.game_count("in_progress").await, 1);
}

// ----- existing progress ----------------------------------------------------

#[tokio::test]
async fn check_existing_progress_requires_a_started_round() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app.get_as("/gameapi/checkexistingprogress", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["exists"], false);

    app.get_as("/gameapi/start", &cookie).await;
    let response = app.get_as("/gameapi/checkexistingprogress", &cookie).await;
    assert_eq!(response.json["exists"], false);

    let response = app.post_as("/gameapi/selectitem/one", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);

    let response = app.get_as("/gameapi/checkexistingprogress", &cookie).await;
    assert_eq!(response.json["exists"], true);

    app.post_as("/gameapi/restart", &cookie).await;
    let response = app.get_as("/gameapi/checkexistingprogress", &cookie).await;
    assert_eq!(response.json["exists"], false);
}

// ----- rolling --------------------------------------------------------------

#[tokio::test]
async fn rolling_without_a_game_returns_not_found() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app.post_as("/gameapi/rolldice", &cookie).await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game in progress");
}

#[tokio::test]
async fn rolling_returns_five_dice_and_increments_the_roll_count() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    let response = app.post_as("/gameapi/rolldice", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);

    let values = values_from(&response.json);
    assert_eq!(values.len(), 5);
    for value in &values {
        assert!((1..=6).contains(value), "rolled {value}");
    }

    let game = load_game(&app, user_id).await;
    assert_eq!(game.roll_count, 1);
    for (die, value) in game.dice.iter().zip(values.iter()) {
        assert_eq!(die.value, *value as i32);
    }

    let response = app.post_as("/gameapi/rolldice", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(load_game(&app, user_id).await.roll_count, 2);
}

#[tokio::test]
async fn rolling_keeps_locked_dice() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;
    seed_dice(
        &app,
        user_id,
        [6, 0, 0, 0, 0],
        [true, false, false, false, false],
    )
    .await;

    let response = app.post_as("/gameapi/rolldice", &cookie).await;
    let values = values_from(&response.json);

    assert_eq!(values[0], 6);
    for value in &values[1..] {
        assert!((1..=6).contains(value), "rolled {value}");
    }

    let game = load_game(&app, user_id).await;
    assert!(game.dice[0].locked);
    assert_eq!(game.dice[0].value, 6);
}

// ----- locking dice ---------------------------------------------------------

#[tokio::test]
async fn locking_a_die_sets_and_returns_the_lock_state() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    let response = app
        .post_json_as("/gameapi/lockdice/2", json!({ "locked": true }), &cookie)
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(
        response.json["locked"],
        json!([false, false, true, false, false])
    );
    assert!(load_game(&app, user_id).await.dice[2].locked);

    let response = app
        .post_json_as("/gameapi/lockdice/2", json!({ "locked": false }), &cookie)
        .await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["locked"], json!(vec![false; 5]));
    assert!(!load_game(&app, user_id).await.dice[2].locked);
}

#[tokio::test]
async fn locking_is_idempotent() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    for _ in 0..3 {
        let response = app
            .post_json_as("/gameapi/lockdice/4", json!({ "locked": true }), &cookie)
            .await;
        assert_eq!(
            response.json["locked"],
            json!([false, false, false, false, true])
        );
    }

    assert!(load_game(&app, user_id).await.dice[4].locked);
}

#[tokio::test]
async fn every_die_can_be_locked() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    for dice in 0..5 {
        let response = app
            .post_json_as(
                &format!("/gameapi/lockdice/{dice}"),
                json!({ "locked": true }),
                &cookie,
            )
            .await;
        assert_eq!(response.status, StatusCode::OK);
    }

    let game = load_game(&app, user_id).await;
    assert!(game.dice.iter().all(|die| die.locked));
}

#[tokio::test]
async fn locking_rejects_bad_indices_and_missing_lock_states() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    for dice in ["abc", "1.5"] {
        let response = app
            .post_json_as(
                &format!("/gameapi/lockdice/{dice}"),
                json!({ "locked": true }),
                &cookie,
            )
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "dice: {dice:?}");
        assert_eq!(response.error(), "invalid dice index");
    }

    for dice in ["-1", "5", "99"] {
        let response = app
            .post_json_as(
                &format!("/gameapi/lockdice/{dice}"),
                json!({ "locked": true }),
                &cookie,
            )
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "dice: {dice}");
        assert_eq!(response.error(), "No dice with that index");
    }

    for body in [
        json!({}),
        json!({ "locked": null }),
        json!({ "locked": "yes" }),
    ] {
        let response = app
            .post_json_as("/gameapi/lockdice/0", body.clone(), &cookie)
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "body: {body}");
        assert_eq!(response.error(), "missing lock state");
    }

    let response = app
        .send(
            axum::http::Method::POST,
            "/gameapi/lockdice/0",
            Some(&cookie),
            &[],
            axum::body::Body::from("not json"),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "missing lock state");
}

#[tokio::test]
async fn locking_without_a_game_returns_not_found() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app
        .post_json_as("/gameapi/lockdice/0", json!({ "locked": true }), &cookie)
        .await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game in progress");
}

// ----- selecting scoreboard items ------------------------------------------

#[tokio::test]
async fn selecting_without_a_game_returns_not_found() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app.post_as("/gameapi/selectitem/one", &cookie).await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game in progress");
}

#[tokio::test]
async fn selecting_an_unknown_item_is_rejected() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    for item in ["nosuchitem", "ONE", "pair%20"] {
        let response = app
            .post_as(&format!("/gameapi/selectitem/{item}"), &cookie)
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "item: {item:?}");
        assert_eq!(response.error(), "no such scoreboard item");
    }
}

#[tokio::test]
async fn selecting_an_item_scores_it_and_resets_the_round() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;
    seed_dice(&app, user_id, [1, 1, 1, 2, 2], [false; 5]).await;

    let response = app.post_as("/gameapi/selectitem/one", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(response.json["score"], 3);
    assert_eq!(response.json["total"], 3);
    assert_eq!(response.json["subtotal"], 3);
    assert_eq!(response.json["gameover"], false);
    assert_eq!(response.json["roundnumber"], 1);

    let game = load_game(&app, user_id).await;
    assert_eq!(game.scores[0], 3);
    assert!(game.clicked[0]);
    assert_eq!(game.round_num, 1);
    assert_eq!(game.roll_count, 0);
    for die in game.dice {
        assert_eq!(die.value, 0);
        assert!(!die.locked);
    }
}

#[tokio::test]
async fn selecting_an_item_that_scores_zero_is_allowed_once() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;
    seed_dice(&app, user_id, [2, 3, 4, 5, 6], [false; 5]).await;

    let response = app.post_as("/gameapi/selectitem/one", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["score"], 0);
    assert_eq!(response.json["gameover"], false);

    let game = load_game(&app, user_id).await;
    assert!(game.clicked[0]);
    assert_eq!(game.scores[0], 0);

    let response = app.post_as("/gameapi/selectitem/one", &cookie).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "item already selected");
}

#[tokio::test]
async fn selecting_an_item_twice_is_rejected() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    let response = app.post_as("/gameapi/selectitem/mixed", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);

    let response = app.post_as("/gameapi/selectitem/mixed", &cookie).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.error(), "item already selected");
}

#[tokio::test]
async fn selecting_the_sixth_item_can_give_the_upper_section_bonus() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    let mut scores = [0; 15];
    let mut clicked = [false; 15];
    for i in 0..5 {
        scores[i] = 10;
        clicked[i] = true;
    }
    seed_scores(&app, user_id, scores, clicked).await;
    seed_dice(&app, user_id, [6, 6, 6, 6, 6], [false; 5]).await;

    let response = app.post_as("/gameapi/selectitem/six", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["score"], 30);
    assert_eq!(response.json["subtotal"], 80);
    assert_eq!(response.json["total"], 130);
    assert_eq!(response.json["gameover"], false);
    assert_eq!(response.json["roundnumber"], 6);
}

#[tokio::test]
async fn selecting_items_calculates_every_scoreboard_item() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    let expected = [
        ("one", 0),
        ("two", 0),
        ("three", 0),
        ("four", 0),
        ("five", 10),
        ("six", 18),
        ("pair", 12),
        ("doublepair", 22),
        ("triples", 18),
        ("quadruples", 0),
        ("smallstraight", 0),
        ("bigstraight", 0),
        ("fullhouse", 28),
        ("mixed", 28),
        ("quintuples", 0),
    ];

    for (item, score) in expected {
        // Selecting an item resets the dice, so put them back for every item
        seed_dice(&app, user_id, [6, 6, 6, 5, 5], [false; 5]).await;

        let response = app
            .post_as(&format!("/gameapi/selectitem/{item}"), &cookie)
            .await;
        assert_eq!(response.status, StatusCode::OK, "item: {item}");
        assert_eq!(response.json["score"], score, "item: {item}");
    }

    // Selecting the fifteenth item finished the game
    assert_eq!(app.game_count("finished").await, 1);
    let scores: Vec<Option<i32>> = app
        .db()
        .await
        .query_one("SELECT scores FROM games WHERE status = 'finished'", &[])
        .await
        .unwrap()
        .get(0);
    assert!(scores.iter().all(Option::is_some));
}

#[tokio::test]
async fn selecting_all_items_finishes_the_game() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    for (round, item) in ITEMS.iter().enumerate() {
        let response = app
            .post_as(&format!("/gameapi/selectitem/{item}"), &cookie)
            .await;

        assert_eq!(response.status, StatusCode::OK, "item: {item}");
        assert_eq!(response.json["roundnumber"], (round + 1) as i64);
        assert_eq!(
            response.json["gameover"],
            round + 1 == ITEMS.len(),
            "item: {item}"
        );
    }

    assert_eq!(app.game_count("in_progress").await, 0);
    assert_eq!(app.game_count("finished").await, 1);

    let client = app.db().await;
    let row = client
        .query_one(
            "SELECT total_score, finished_at FROM games WHERE status = 'finished'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, i32>(0), 0);
    assert!(
        row.get::<_, Option<chrono::DateTime<chrono::Utc>>>(1)
            .is_some()
    );

    // The finished game is still readable, and a new game can be started
    let response = app.get_as("/gameapi/getgamestats", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["total"], 0);

    let response = app.get_as("/gameapi/start", &cookie).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["roll_count"], 0);
    assert_eq!(app.game_count("in_progress").await, 1);
    assert_eq!(app.game_count("finished").await, 1);
}

#[tokio::test]
async fn selecting_after_the_game_is_over_returns_not_found() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    for item in ITEMS {
        app.post_as(&format!("/gameapi/selectitem/{item}"), &cookie)
            .await;
    }

    let response = app.post_as("/gameapi/selectitem/one", &cookie).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game in progress");
}

// ----- game stats -----------------------------------------------------------

#[tokio::test]
async fn game_stats_without_any_game_returns_not_found() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app.get_as("/gameapi/getgamestats", &cookie).await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.error(), "no game found");
}

#[tokio::test]
async fn game_stats_returns_the_active_game() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    let mut scores = [0; 15];
    let mut clicked = [false; 15];
    scores[0] = 3;
    scores[1] = 4;
    scores[6] = 12;
    clicked[0] = true;
    clicked[1] = true;
    clicked[6] = true;
    seed_scores(&app, user_id, scores, clicked).await;

    let response = app.get_as("/gameapi/getgamestats", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(response.json["scorearray"], json!(scores));
    assert_eq!(response.json["subtotal"], 7);
    assert_eq!(response.json["total"], 19);
}

#[tokio::test]
async fn game_stats_falls_back_to_the_finished_game() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let mut game = dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    game.scores[0] = 6;
    game.scores[1] = 8;
    game.clicked[0] = true;
    game.clicked[1] = true;
    dbapi::save_game(&app.state, &game).await.unwrap();
    dbapi::finish_game(&app.state, user_id, 14).await.unwrap();

    let response = app.get_as("/gameapi/getgamestats", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["scorearray"], json!(game.scores));
    assert_eq!(response.json["total"], 14);
    assert_eq!(response.json["subtotal"], 14);
}

#[tokio::test]
async fn game_stats_prefers_an_active_game_over_a_finished_one() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let mut finished = dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    finished.scores[0] = 1;
    finished.clicked[0] = true;
    dbapi::save_game(&app.state, &finished).await.unwrap();
    dbapi::finish_game(&app.state, user_id, 1).await.unwrap();

    let mut active = dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    active.scores[0] = 3;
    active.clicked[0] = true;
    dbapi::save_game(&app.state, &active).await.unwrap();

    let response = app.get_as("/gameapi/getgamestats", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["scorearray"][0], 3);
    assert_eq!(response.json["total"], 3);
}

#[tokio::test]
async fn game_stats_uses_the_most_recently_finished_game() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let mut old_scores = [0; 15];
    old_scores[0] = 1;
    let mut new_scores = [0; 15];
    new_scores[0] = 5;

    app.insert_finished_game(user_id, old_scores, Some(1), 3600)
        .await;
    app.insert_finished_game(user_id, new_scores, Some(5), 60)
        .await;

    let response = app.get_as("/gameapi/getgamestats", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["scorearray"][0], 5);
    assert_eq!(response.json["total"], 5);
}

// ----- restart --------------------------------------------------------------

#[tokio::test]
async fn restart_deletes_only_the_active_game() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let mut finished = dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();
    finished.scores[0] = 7;
    finished.clicked[0] = true;
    dbapi::save_game(&app.state, &finished).await.unwrap();
    dbapi::finish_game(&app.state, user_id, 7).await.unwrap();
    dbapi::create_active_game(&app.state, user_id)
        .await
        .unwrap();

    assert_eq!(app.game_count("in_progress").await, 1);
    assert_eq!(app.game_count("finished").await, 1);

    let response = app.post_as("/gameapi/restart", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
    assert_eq!(app.game_count("in_progress").await, 0);
    assert_eq!(app.game_count("finished").await, 1);
}

#[tokio::test]
async fn restart_without_a_game_still_succeeds() {
    let app = TestApp::new(true).await;
    let (_, cookie) = app.logged_in_user("alice", PASSWORD).await;

    let response = app.post_as("/gameapi/restart", &cookie).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["success"], true);
}

#[tokio::test]
async fn each_user_only_sees_their_own_game() {
    let app = TestApp::new(true).await;
    let (alice_id, alice_cookie) = app.logged_in_user("alice", PASSWORD).await;
    let (bob_id, bob_cookie) = app.logged_in_user("bob", PASSWORD).await;

    let alice = app.get_as("/gameapi/start", &alice_cookie).await;
    assert_eq!(alice.status, StatusCode::OK);

    let bob = app.get_as("/gameapi/start", &bob_cookie).await;
    assert_eq!(bob.status, StatusCode::OK);

    seed_dice(&app, alice_id, [1, 1, 1, 1, 1], [true; 5]).await;
    seed_dice(&app, bob_id, [2, 2, 2, 2, 2], [false; 5]).await;

    let alice = app.get_as("/gameapi/start", &alice_cookie).await;
    let bob = app.get_as("/gameapi/start", &bob_cookie).await;

    assert_eq!(alice.json["dice"], json!(vec![1; 5]));
    assert_eq!(bob.json["dice"], json!(vec![2; 5]));

    app.post_as("/gameapi/restart", &alice_cookie).await;
    assert_eq!(app.game_count("in_progress").await, 1);

    let response = app
        .get_as("/gameapi/checkexistingprogress", &bob_cookie)
        .await;
    assert_eq!(response.json["exists"], false);
}

// ----- dice values are stored and returned correctly -----------------------

#[tokio::test]
async fn game_data_round_trips_through_the_database() {
    let app = TestApp::new(true).await;
    let (user_id, cookie) = app.logged_in_user("alice", PASSWORD).await;
    app.get_as("/gameapi/start", &cookie).await;

    let mut game = load_game(&app, user_id).await;
    game.scores = [1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7, 0, 8];
    game.clicked = [
        true, false, true, false, true, false, true, false, true, false, true, false, true, false,
        true,
    ];
    game.dice = [
        DiceData {
            value: 6,
            locked: true,
        },
        DiceData {
            value: 0,
            locked: false,
        },
        DiceData {
            value: 3,
            locked: true,
        },
        DiceData {
            value: 0,
            locked: false,
        },
        DiceData {
            value: 1,
            locked: false,
        },
    ];
    game.round_num = 7;
    game.roll_count = 2;

    let id = dbapi::save_game(&app.state, &game).await.unwrap();
    let loaded = load_game(&app, user_id).await;

    assert_eq!(loaded.id, id);
    assert_eq!(loaded.user_id, user_id);
    assert_eq!(loaded.scores, game.scores);
    assert_eq!(loaded.clicked, game.clicked);
    assert_eq!(loaded.round_num, 7);
    assert_eq!(loaded.roll_count, 2);
    for (loaded, expected) in loaded.dice.iter().zip(game.dice.iter()) {
        assert_eq!(loaded.value, expected.value);
        assert_eq!(loaded.locked, expected.locked);
    }

    // Unselected items are stored as NULL, selected zeroes as zero
    let scores: Vec<Option<i32>> = app
        .db()
        .await
        .query_one("SELECT scores FROM games WHERE id = $1", &[&id])
        .await
        .unwrap()
        .get(0);
    assert_eq!(scores[0], Some(1));
    assert_eq!(scores[1], None);
    assert_eq!(scores[2], Some(2));
}
