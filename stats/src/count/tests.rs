use super::*;
use crate::items::{SUMMONERS_RIFT, tests::made_up};

fn items() -> Items {
    Items::read(&made_up(), SUMMONERS_RIFT).unwrap()
}

/// Ten made-up players: champions 11 to 15 on the winning side, 21 to 25 on the other.
pub fn game(version: &str) -> Value {
    let players: Vec<Value> = (0..10)
        .map(|index| {
            let side = index / 5;
            json!({
                "participantId": index + 1,
                "puuid": format!("secret-puuid-{index}"),
                "riotIdGameName": format!("Secret Name {index}"),
                "summonerName": format!("Secret Name {index}"),
                "championId": 11 + 10 * side + index % 5,
                "teamId": 100 + 100 * side,
                "win": side == 0,
                "teamPosition": ROLES[index % 5],
                "summoner1Id": 12,
                "summoner2Id": 4,
                "gameEndedInEarlySurrender": false,
                "perks": {
                    "statPerks": {"defense": 5011, "flex": 5008, "offense": 5005},
                    "styles": [
                        {"description": "primaryStyle", "style": 8000, "selections":
                            [{"perk": 8005}, {"perk": 9111}, {"perk": 9104}, {"perk": 8014}]},
                        {"description": "subStyle", "style": 8300, "selections":
                            [{"perk": 8304}, {"perk": 8345}]},
                    ],
                },
            })
        })
        .collect();
    json!({
        "metadata": {"participants": ["secret-puuid-0"]},
        "info": {
            "queueId": 420,
            "gameDuration": 1800,
            "gameVersion": version,
            "participants": players,
            "teams": [
                {"bans": [{"championId": 99}, {"championId": -1}]},
                {"bans": [{"championId": 99}, {"championId": 7}]},
            ],
        },
    })
}

/// What the first player does. The others do nothing.
pub fn timeline() -> Value {
    let item = |kind: &str, at: i64, id: i64| json!({"type": kind, "timestamp": at, "participantId": 1, "itemId": id});
    let buy = |at, id| item("ITEM_PURCHASED", at, id);
    let sell = |at, id| item("ITEM_SOLD", at, id);
    let undo = |at: i64, before: i64, after: i64| {
        json!({"type": "ITEM_UNDO", "timestamp": at, "participantId": 1,
            "beforeId": before, "afterId": after})
    };
    let mut events = vec![
        buy(5_000, 3340),
        buy(6_000, 1055),
        buy(7_000, 2003),
        buy(8_000, 2003),
        // Bought and taken back, and bought and sold again.
        buy(9_000, 1001),
        undo(10_000, 1001, 0),
        buy(11_000, 1038),
        sell(12_000, 1038),
        // A sale that is taken back.
        sell(13_000, 1055),
        undo(14_000, 0, 1055),
        buy(300_000, 3006),
        buy(400_000, 6672),
        buy(500_000, 3036),
        undo(501_000, 3036, 0),
        buy(600_000, 3031),
        buy(700_000, 3094),
        buy(800_000, 3072),
        sell(850_000, 6672),
        buy(860_000, 6672),
        buy(900_000, 3047),
        buy(950_000, 6673),
    ];
    // W, Q, E, then Q to five, then E to five, then W.
    for slot in [2, 1, 3, 1, 1, 4, 1, 1, 3, 3, 4, 3, 3, 2, 2] {
        events.push(json!({"type": "SKILL_LEVEL_UP", "participantId": 1,
            "skillSlot": slot, "levelUpType": "NORMAL"}));
    }
    events.insert(
        0,
        json!({"type": "SKILL_LEVEL_UP", "participantId": 1,
        "skillSlot": 1, "levelUpType": "EVOLVE"}),
    );
    json!({
        "metadata": {"participants": ["secret-puuid-0"]},
        "info": {
            "participants": [{"participantId": 1, "puuid": "secret-puuid-0"}],
            "frames": [{"events": events}],
        },
    })
}

fn counted() -> Count {
    let mut count = Count::new("euw1", "EMERALD");
    assert!(count.add("EUW1_1", &game("16.24.1.1"), &timeline(), &items()));
    count
}

#[test]
fn counts_a_whole_match() {
    let result = counted().result(5);
    assert_eq!(result["format"], 1);
    assert_eq!(result["platform"], "euw1");
    assert_eq!(result["tier"], "EMERALD");
    assert_eq!(result["patch"], "16.24");
    assert_eq!(result["updated"], 5);
    assert_eq!(result["matches"], 1);
    assert_eq!(result["bans"], json!({"99": 1, "7": 1}));
    assert_eq!(result["champions"].as_object().unwrap().len(), 10);
    let both = |ids: Value| json!([{"ids": ids, "games": 1, "wins": 1}]);
    assert_eq!(
        result["champions"]["11"]["TOP"],
        json!({
            "games": 1,
            "wins": 1,
            "runes": [{"primary": 8000, "secondary": 8300, "games": 1, "wins": 1,
                "runes": [8005, 9111, 9104, 8014, 8304, 8345, 5005, 5008, 5011]}],
            "spells": both(json!([4, 12])),
            "start": both(json!([1055, 2003, 2003])),
            "boots": both(json!([3006])),
            "core": both(json!([6672, 3031, 3094])),
            "late": [{"ids": [3072], "games": 1, "wins": 1},
                {"ids": [6673], "games": 1, "wins": 1}],
            "skills": [{"start": "WQE", "max": "QEW", "games": 1, "wins": 1}],
            "versus": [{"id": 21, "games": 1, "wins": 1}],
            "duo": [{"role": "JUNGLE", "id": 12, "games": 1, "wins": 1}],
            "matchups": {},
        })
    );
    let other = &result["champions"]["25"]["UTILITY"];
    assert_eq!(other["wins"], 0);
    assert_eq!(other["versus"], json!([{"id": 15, "games": 1, "wins": 0}]));
    assert_eq!(other["core"], json!([]));
    assert_eq!(
        other["duo"],
        json!([{"role": "BOTTOM", "id": 24, "games": 1, "wins": 0}])
    );
    let jungle = result["champions"]["12"]["JUNGLE"]["duo"].as_array();
    assert_eq!(jungle.unwrap().len(), 2);
    // There is nothing to compare one patch with.
    assert_eq!(result["change"], Value::Null);
}

#[test]
fn leading_skills_count_when_none_is_full() {
    let level = |slot: i64| json!({"type": "SKILL_LEVEL_UP", "skillSlot": slot});
    let events: Vec<Value> = [3, 1, 2, 3, 2].into_iter().map(level).collect();
    let events: Vec<&Value> = events.iter().collect();
    assert_eq!(skills(&events), Some(("EQW".into(), "EWQ".into())));
    assert_eq!(skills(&events[..2]), None);
}

#[test]
fn skips_matches_that_do_not_count() {
    let mut count = Count::new("euw1", "EMERALD");
    let change = |path: &str, value: Value| {
        let mut game = game("16.24.1");
        *game.pointer_mut(path).unwrap() = value;
        game
    };
    let skipped = [
        change(
            "/info/participants/7/gameEndedInEarlySurrender",
            json!(true),
        ),
        change("/info/queueId", json!(440)),
        change("/info/gameDuration", json!(299)),
        change("/info/participants", json!([])),
        change("/info/gameVersion", json!("?")),
    ];
    for (index, one) in skipped.iter().enumerate() {
        let id = format!("EUW1_{index}");
        assert!(!count.add(&id, one, &timeline(), &items()));
        assert!(count.seen(&id));
    }
    assert_eq!(count.matches(), (0, 0));
    assert!(count.patches().is_empty());
}

#[test]
fn a_match_without_a_timeline_is_tried_again() {
    let mut count = Count::new("euw1", "EMERALD");
    assert!(!count.add("EUW1_1", &game("16.24.1"), &json!({}), &items()));
    assert!(!count.seen("EUW1_1"));
}

#[test]
fn a_seen_match_is_not_counted_twice() {
    let mut count = counted();
    assert!(!count.add("EUW1_1", &game("16.24.1.1"), &timeline(), &items()));
    assert_eq!(count.matches(), (1, 0));
}

#[test]
fn the_last_two_patches_count_together() {
    let mut count = counted();
    count.place = (4, 2);
    let add = |count: &mut Count, id: &str, version: &str| {
        count.add(id, &game(version), &timeline(), &items())
    };
    // 16.9 is older than 16.24, although it sorts after it as text.
    assert!(add(&mut count, "EUW1_2", "16.9.1"));
    assert_eq!(count.patches(), ["16.24", "16.9"]);
    assert_eq!(count.result(0)["matches"], 2);
    assert_eq!(count.result(0)["champions"]["11"]["TOP"]["games"], 2);
    assert_eq!(
        count.result(0)["champions"]["11"]["TOP"]["core"][0]["games"],
        2
    );
    // A new year pushes the oldest one out.
    assert!(add(&mut count, "EUW1_3", "17.1.1"));
    assert_eq!(count.patches(), ["17.1", "16.24"]);
    assert!(!count.seen("EUW1_2") && count.seen("EUW1_1") && count.seen("EUW1_3"));
    assert_eq!(count.verdict("EUW1_4", &game("16.9.1")), Verdict::TooOld);
    assert_eq!(count.place, (4, 2));
    // With enough matches the newest one stands alone, and older matches are left out.
    count.patches[0].ranked.matches = ENOUGH;
    assert_eq!(count.patches(), ["17.1"]);
    assert_eq!(count.result(0)["champions"]["11"]["TOP"]["games"], 1);
    assert_eq!(count.verdict("EUW1_5", &game("16.24.1")), Verdict::TooOld);
    // The one before it stays, to compare with.
    let change = &count.result(0)["change"];
    assert_eq!(change["now"]["patch"], "17.1");
    assert_eq!(change["before"]["patch"], "16.24");
    assert_eq!(
        change["before"]["ranked"],
        json!({"matches": 1, "bans": {"99": 1, "7": 1},
            "champions": change["now"]["ranked"]["champions"]})
    );
    assert_eq!(
        change["before"]["ranked"]["champions"]["11"],
        json!({"TOP": {"games": 1, "wins": 1}})
    );
}

#[test]
fn a_patch_in_between_takes_the_place_of_an_older_one() {
    let mut count = Count::new("euw1", "EMERALD_PLUS");
    for (id, version) in [
        ("EUW1_1", "16.22.1"),
        ("EUW1_2", "16.24.1"),
        ("EUW1_3", "16.23.1"),
    ] {
        assert!(count.add(id, &game(version), &timeline(), &items()));
    }
    assert_eq!(count.patches(), ["16.24", "16.23"]);
    assert_eq!(count.verdict("EUW1_4", &game("16.22.1")), Verdict::TooOld);
}

#[test]
fn aram_is_counted_apart() {
    let mut count = counted();
    let mut aram = game("16.24.1");
    aram["info"]["queueId"] = json!(ARAM);
    aram["info"]["teams"] = json!([]);
    for player in aram["info"]["participants"].as_array_mut().unwrap() {
        player["teamPosition"] = json!("");
    }
    assert!(count.add("EUW1_2", &aram, &timeline(), &items()));
    let result = count.result(0);
    assert_eq!((count.matches(), &result["matches"]), ((1, 1), &json!(1)));
    assert_eq!(result["aram"]["matches"], 1);
    let one = &result["aram"]["champions"]["11"]["ANY"];
    assert_eq!((&one["games"], &one["versus"]), (&json!(1), &json!([])));
    assert_eq!(one["core"][0]["ids"], json!([6672, 3031, 3094]));
    assert_eq!(result["champions"]["11"]["TOP"]["games"], 1);
}

#[test]
fn keeps_only_the_most_played_combinations() {
    let mut count = counted();
    let role = count.patches[0]
        .ranked
        .champions
        .get_mut("11")
        .unwrap()
        .get_mut("TOP")
        .unwrap();
    for kind in ["core", "versus", "duo"] {
        let combinations = role.kinds.get_mut(kind).unwrap();
        combinations.clear();
        for index in 0..500 {
            combinations.insert(index.to_string(), [index, 0]);
        }
    }
    count.prune();
    let kinds = &count.patches[0].ranked.champions["11"]["TOP"].kinds;
    assert_eq!(kinds["core"].len(), KEPT);
    assert!(kinds["core"].contains_key("499") && !kinds["core"].contains_key("299"));
    assert_eq!((kinds["versus"].len(), kinds["duo"].len()), (500, 500));
    let result = count.result(0);
    let top = &result["champions"]["11"]["TOP"];
    assert_eq!(top["core"].as_array().unwrap().len(), 8);
    assert_eq!(top["core"][0]["games"], 499);
    assert_eq!(top["versus"].as_array().unwrap().len(), 500);
}

#[test]
fn goes_on_from_the_work_file() {
    let mut count = counted();
    count.place = (3, 1);
    let text = count.work().to_string();
    let read = Count::from_work(serde_json::from_str(&text).unwrap()).unwrap();
    assert_eq!(read.result(1), count.result(1));
    assert_eq!(read.work(), count.work());
    assert!(read.seen("EUW1_1"));
    assert!(Count::from_work(json!({})).is_none());
    assert!(Count::from_work(json!({"format": 2})).is_none());
}

#[test]
fn neither_file_says_anything_about_players() {
    let count = counted();
    for text in [count.work().to_string(), count.result(1).to_string()] {
        let text = text.to_lowercase();
        assert!(!text.contains("secret"));
        assert!(!text.contains("puuid"));
        assert!(!text.contains("name"));
        assert!(!text.contains("summoner"));
    }
}

#[test]
fn finds_what_wins_against_one_opponent() {
    let mut role = Role {
        total: [1000, 500],
        ..Role::default()
    };
    let mut set = |kind: &str, all: &[(&str, Tally)]| {
        let all = all.iter().map(|&(key, tally)| (key.to_owned(), tally));
        role.kinds.insert(kind.to_owned(), all.collect());
    };
    set("versus", &[("17", [100, 50]), ("86", [19, 19])]);
    set(
        "core",
        &[
            ("1,2,3", [300, 150]),
            ("1,3,2", [100, 60]),
            ("4,5,6", [300, 150]),
            ("7,8,9", [90, 45]),
        ],
    );
    set("skills", &[("QWE QEW", [500, 250])]);
    set("runes", &[("80,82,8437,1,2,3,4,5,6,7,8", [500, 250])]);
    set(
        "against",
        &[
            // Item 4 wins more here. Five won games of item 7 prove less than that. Item 1 loses.
            ("17 core 1", [50, 20]),
            ("17 core 4", [40, 27]),
            ("17 core 7", [5, 5]),
            ("17 boots 3047", [4, 4]),
            ("17 skills QWE QEW", [19, 19]),
            ("17 runes 8437", [60, 33]),
            ("86 core 1", [19, 19]),
        ],
    );
    let result = role_result(&role);
    assert_eq!(result["matchups"].as_object().unwrap().len(), 1);
    let build = &result["matchups"]["17"];
    assert_eq!((&build["games"], &build["wins"]), (&json!(100), &json!(50)));
    assert_eq!(
        build["core"],
        json!([
            {"ids": [4, 5, 6], "games": 40, "wins": 27},
            {"ids": [7, 8, 9], "games": 5, "wins": 5},
        ])
    );
    assert_eq!(
        (&build["boots"], &build["skills"]),
        (&json!([]), &json!([]))
    );
    assert_eq!(
        build["runes"][0]["runes"],
        json!([8437, 1, 2, 3, 4, 5, 6, 7, 8])
    );
}

#[test]
fn counts_choices_against_the_lane_opponent() {
    let items = Items::read(
        &crate::items::tests::made_up(),
        crate::items::SUMMONERS_RIFT,
    )
    .unwrap();
    let mut count = Count::new("euw1", "EMERALD_PLUS");
    assert!(count.add("EUW1_1", &game("16.24.1"), &timeline(), &items));
    let work = count.work().to_string();
    assert!(work.contains("\"21 core 6672\":[1,1]"), "{work}");
}
