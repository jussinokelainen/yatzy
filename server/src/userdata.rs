/// Struct used for handling ongoing games' data.
/// scores and clicked mirror the scores array of the games database
/// table, where a NULL value means the item has not been selected yet.
#[derive(Clone, Default)]
pub struct GameData {
    // Kept like in the original server, the row is written but
    // nothing is answered based on it
    #[allow(dead_code)]
    pub id: i64,
    pub user_id: i64,
    pub scores: [i32; 15],
    pub clicked: [bool; 15],
    pub dice: [DiceData; 5],
    // Stored in the turn_count column of the games table
    pub round_num: i32,
    pub roll_count: i32,
}

/// Struct used by GameData to store dice state
#[derive(Clone, Copy, Default)]
pub struct DiceData {
    pub value: i32,
    pub locked: bool,
}

/// Struct describing a logged in user, filled from
/// the sessions and users database tables
#[derive(Clone)]
pub struct UserInfo {
    pub id: i64,
    pub username: String,
    pub allowed: bool,
}

/// Resets the dice of the given game to unlocked and 0
pub fn reset_dice(game: &mut GameData) {
    for die in &mut game.dice {
        die.value = 0;
        die.locked = false;
    }
}

/// Function to calculate the total and subtotal of the given game
/// returns (total, subTotal)
pub fn calculate_total(game: &GameData) -> (i32, i32) {
    let mut total = 0;
    let mut sub_total = 0;

    for score in game.scores.iter().take(6) {
        total += score;
        sub_total += score;
    }

    // Check if bonus is given
    if total >= 63 {
        total += 50;
    }

    for score in game.scores.iter().skip(6) {
        total += score;
    }

    (total, sub_total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game_with_scores(scores: [i32; 15]) -> GameData {
        GameData {
            scores,
            ..GameData::default()
        }
    }

    #[test]
    fn empty_game_scores_zero() {
        assert_eq!(calculate_total(&GameData::default()), (0, 0));
    }

    #[test]
    fn subtotal_contains_only_the_upper_section() {
        let mut scores = [0; 15];
        scores[0] = 3;
        scores[1] = 4;
        scores[2] = 5;
        scores[3] = 6;
        scores[4] = 7;
        scores[5] = 8;
        scores[6] = 100;
        scores[7] = 200;
        scores[14] = 50;

        assert_eq!(calculate_total(&game_with_scores(scores)), (383, 33));
    }

    #[test]
    fn bonus_needs_exactly_63_in_the_upper_section() {
        let mut scores = [0; 15];
        scores[0] = 10;
        scores[1] = 10;
        scores[2] = 10;
        scores[3] = 10;
        scores[4] = 10;
        scores[5] = 13;

        assert_eq!(calculate_total(&game_with_scores(scores)), (113, 63));

        scores[5] = 12;
        assert_eq!(calculate_total(&game_with_scores(scores)), (62, 62));
    }

    #[test]
    fn bonus_is_not_part_of_the_subtotal() {
        let mut scores = [0; 15];
        for score in scores.iter_mut().take(6) {
            *score = 11;
        }

        let (total, subtotal) = calculate_total(&game_with_scores(scores));
        assert_eq!(subtotal, 66);
        assert_eq!(total, 116);
    }

    #[test]
    fn reset_dice_unlocks_and_zeroes_every_die() {
        let mut game = GameData {
            dice: [
                DiceData {
                    value: 1,
                    locked: true,
                },
                DiceData {
                    value: 2,
                    locked: false,
                },
                DiceData {
                    value: 3,
                    locked: true,
                },
                DiceData {
                    value: 4,
                    locked: true,
                },
                DiceData {
                    value: 5,
                    locked: false,
                },
            ],
            ..GameData::default()
        };

        reset_dice(&mut game);

        for die in game.dice {
            assert_eq!(die.value, 0);
            assert!(!die.locked);
        }
    }

    #[test]
    fn reset_dice_leaves_the_scores_alone() {
        let mut game = game_with_scores([1; 15]);
        reset_dice(&mut game);
        assert_eq!(game.scores, [1; 15]);
    }
}
