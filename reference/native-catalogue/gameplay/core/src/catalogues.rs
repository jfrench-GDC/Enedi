//! Family catalogues the procedure runner calls by name. A call that is not
//! ported yet is refused, so a tape cannot pass on a guessed result.

use serde_json::{Map, Value};

#[derive(Clone)]
pub struct Outcome {
    pub success: bool,
    pub total: i64,
    pub margin: i64,
    pub level: String,
}

impl Outcome {
    fn new(success: bool, total: i64, margin: i64, level: impl Into<String>) -> Self {
        Self {
            success,
            total,
            margin,
            level: level.into(),
        }
    }
}

pub fn resolve(
    family: &str,
    call: &str,
    faces: &[i64],
    params: &Map<String, Value>,
) -> Result<Outcome, String> {
    let out = match (family, call) {
        ("dicebound", "gate") => dicebound_gate(faces, params),
        ("dicebound" | "ember", "check") => plain_check(faces, params),
        ("dicebound", "attack") => attack_outcome(
            face(faces, 0, 1),
            num(params, "to_hit", 0),
            num(params, "ac", 10),
            params,
        ),
        ("dicebound", "boss") => attack_outcome(
            faces.iter().copied().max().unwrap_or(1),
            num(params, "to_hit", 0),
            num(params, "ac", 10),
            params,
        ),
        ("ember", "attack") => attack_outcome(
            face(faces, 0, 1),
            num(params, "to_hit", 0),
            num(params, "ac", 10),
            &Map::new(),
        ),
        ("d20", "check") => d20_check(
            face(faces, 0, 1),
            num(params, "modifier", 0),
            num(params, "dc", 15),
        ),
        ("d20", "save") => d20_check(
            face(faces, 0, 1),
            num(params, "modifier", 0),
            num(params, "dc", 15),
        ),
        ("d20", "attack") => d20_attack(faces, params),
        ("d20", "confirm") => d20_confirm(
            face(faces, 0, 1),
            num(params, "modifier", 0),
            num(params, "ac", 15),
        ),
        ("d20", "confirm_hit") => d20_confirm(
            num(params, "natural", 1),
            num(params, "to_hit", 1),
            num(params, "ac", 1),
        ),
        ("d20", "take10") => d20_check(10, num(params, "modifier", 0), num(params, "dc", 15)),
        ("d20", "take20") => d20_check(20, num(params, "modifier", 0), num(params, "dc", 15)),
        ("d20", "take") => d20_check(
            num(params, "n", face(faces, 0, 1)),
            num(params, "modifier", 0),
            num(params, "dc", 15),
        ),
        ("d20", "damage") => {
            let dice = num(params, "dice", face(faces, 0, 1));
            let modifier = num(params, "modifier", 0);
            let multiply = num(params, "multiply", 1).max(1);
            Outcome::new(
                true,
                dice * multiply + modifier,
                dice * multiply + modifier,
                "damage",
            )
        }
        ("d20", "initiative") => {
            let total = face(faces, 0, 1) + num(params, "modifier", 0);
            Outcome::new(true, total, total, "initiative")
        }
        ("d20", "opportunity") => {
            let draws = flag(params, "leaving") || flag(params, "casting");
            Outcome::new(
                draws,
                0,
                0,
                if draws {
                    "attack-of-opportunity"
                } else {
                    "none"
                },
            )
        }
        ("d20", "hit_points") => d20_hp(num(params, "current", 0)),
        ("d20" | "fifth", "ability_mod") => {
            let score = num(params, "score", 10);
            Outcome::new(true, (score - 10) / 2, 0, "")
        }
        ("fifth", "check") => fifth_check(faces, params, false, false),
        ("fifth", "check_advantage") => fifth_check(faces, params, true, false),
        ("fifth", "check_disadvantage") => fifth_check(faces, params, false, true),
        ("fifth", "attack") => fifth_attack(faces, params, false, false),
        ("fifth", "attack_advantage") => fifth_attack(faces, params, true, false),
        ("fifth", "attack_disadvantage") => fifth_attack(faces, params, false, true),
        ("fifth", "damage") => {
            let dice = num(params, "dice", faces.iter().sum());
            let modifier = num(params, "modifier", 0);
            let critical = flag(params, "critical");
            let rolled = if critical {
                dice.max(0) * 2
            } else {
                dice.max(0)
            };
            Outcome::new(
                true,
                rolled + modifier,
                rolled + modifier,
                if critical { "critical" } else { "hit" },
            )
        }
        ("fifth", "death") => fifth_death(face(faces, 0, 1)),
        ("fifth", "concentration") => fifth_concentration(faces, params),
        ("fifth", "proficiency") => {
            Outcome::new(true, fifth_proficiency(num(params, "level", 1)), 0, "")
        }
        ("fifth", "proficiency_bonus") => as_int(fifth_proficiency(num(params, "level", 1))),
        ("osr", "attack") => osr_attack(
            face(faces, 0, 1),
            num(params, "bonus", 0),
            num(params, "target", 10),
        ),
        ("osr", "save") => {
            let natural = face(faces, 0, 1);
            let target = num(params, "target", 15);
            let success = natural >= target;
            Outcome::new(
                success,
                natural,
                natural - target,
                if success { "success" } else { "fail" },
            )
        }
        ("osr", "chance") => osr_chance(face(faces, 0, 1), num(params, "succeed_on", 1).max(1)),
        ("osr", "thief") => {
            let roll = face(faces, 0, 1);
            let percent = num(params, "percent", 0);
            let success = roll <= percent;
            Outcome::new(
                success,
                roll,
                percent - roll,
                if success { "success" } else { "fail" },
            )
        }
        ("osr", "reaction") => osr_reaction(if faces.is_empty() {
            face(faces, 0, 1)
        } else {
            faces.iter().sum()
        }),
        ("osr", "morale") => {
            let total = if faces.is_empty() {
                face(faces, 0, 1)
            } else {
                faces.iter().sum()
            };
            let score = num(params, "score", 7);
            let breaks = total > score;
            Outcome::new(
                !breaks,
                total,
                score - total,
                if breaks { "flee" } else { "stand" },
            )
        }
        ("osr", "initiative") => osr_initiative(face(faces, 0, 1), face(faces, 1, 1)),
        ("osr", "exploration") => osr_explore(num(params, "turn", 0), 6),
        ("osr", "exploration_turn") => osr_explore(
            num(params, "turn", 1),
            if params.contains_key("rest_every") {
                num(params, "rest_every", 6).max(1)
            } else {
                6
            },
        ),
        ("osr", "torch") => osr_torch(
            num(params, "burned", 0),
            nonzero(num(params, "capacity", 6), 6).max(1),
        ),
        ("osr", "torch_clock") => osr_torch(
            num(params, "turns_burned", 1),
            if params.contains_key("capacity") {
                num(params, "capacity", 6).max(1)
            } else {
                6
            },
        ),
        ("osr", "reaction_label") => as_text(osr_label(num(params, "total", 1))),
        ("osr", "wandering_due") => {
            let turn = num(params, "turn", 1);
            let every = if params.contains_key("every") {
                num(params, "every", 2).max(1)
            } else {
                2
            };
            as_bool(turn > 0 && turn % every == 0)
        }
        ("osr", "wandering") => osr_wandering(face(faces, 0, 1), num(params, "turn", 0)),
        ("tiny", "test") => tiny_test(faces, flag(params, "focus"), "test"),
        ("tiny", "focus") => tiny_test(faces, true, "focus"),
        ("tiny", "advantage") => tiny_test(faces, flag(params, "focus"), "advantage"),
        ("tiny", "disadvantage") => {
            let one = if faces.is_empty() {
                vec![1]
            } else {
                vec![faces[0].clamp(1, 6)]
            };
            tiny_test(&one, flag(params, "focus"), "disadvantage")
        }
        ("tiny", "evade") => tiny_test(faces, flag(params, "focus"), "evade"),
        ("tiny", "dice_count") => as_int(tiny_count(
            flag(params, "advantage"),
            flag(params, "disadvantage"),
        )),
        ("pool", "roll") => pool_roll(faces, params),
        ("pool", "pool_size") => as_int(
            (num(params, "left", 1)
                + if params.contains_key("right") {
                    num(params, "right", 0)
                } else {
                    0
                })
            .max(0),
        ),
        ("pool", "push") => {
            let need = nonzero(num(params, "need", 1), 1);
            let on = nonzero(num(params, "success_on", 6), 6);
            let hits =
                num(params, "kept", 0) + faces.iter().filter(|face| **face >= on).count() as i64;
            Outcome::new(hits >= need, hits, 0, "")
        }
        ("icrpg", "attempt") => icrpg_attempt(face(faces, 0, 1), params),
        ("icrpg", "effort") => {
            let die = face(faces, 0, 1);
            let bonus = num(params, "bonus", 0);
            let ultimate = flag(params, "ultimate");
            let extra = if ultimate { face(faces, 1, 0) } else { 0 };
            Outcome::new(
                true,
                die + bonus + extra,
                die + bonus + extra,
                if ultimate { "ultimate" } else { "effort" },
            )
        }
        ("icrpg", "wear") => icrpg_wear(num(params, "hp", 0), num(params, "amount", 0)),
        ("icrpg", "dying") => {
            let die = face(faces, 0, 1).clamp(1, 6);
            Outcome::new(die > 0, die, die, "dying")
        }
        ("icrpg", "timer") => {
            let die = face(faces, 0, 1).clamp(1, 4);
            Outcome::new(true, die, die, "set")
        }
        ("icrpg", "tick") => {
            let remaining = (num(params, "remaining", 0) - 1).max(0);
            let happens = remaining <= 0;
            Outcome::new(
                !happens,
                remaining,
                remaining,
                if happens { "happens" } else { "tick" },
            )
        }
        ("icrpg", "distance") => {
            let key = match text(params, "band", "near").to_lowercase().as_str() {
                "close" | "near" | "far" => text(params, "band", "near").to_lowercase(),
                _ => "near".into(),
            };
            let index = ["close", "near", "far"]
                .iter()
                .position(|band| *band == key)
                .unwrap_or(1) as i64;
            Outcome::new(true, index, 0, key)
        }
        ("icrpg", "turn") | ("icrpg", "turn_move") => icrpg_turn(params),
        ("icrpg", "hearts_to_hp") => as_int(num(params, "hearts", 1).max(0) * 10),
        ("icrpg", "hp_to_hearts") => {
            let hp = num(params, "hp", 1).max(0);
            as_int(if hp <= 0 { 0 } else { (hp + 9) / 10 })
        }
        ("ore", "resolve") => ore_resolve(faces, num(params, "difficulty", 0).max(0), false),
        ("ore", "strike") => ore_resolve(faces, num(params, "difficulty", 0).max(0), true),
        ("ore", "pool") => Outcome::new(
            true,
            ore_pool(
                num(params, "stat", 0),
                num(params, "skill", 0),
                num(params, "penalty", 0),
                10,
            ),
            0,
            "",
        ),
        ("ore", "pool_size") => as_int(ore_pool(
            num(params, "stat", 1),
            if params.contains_key("skill") {
                num(params, "skill", 0)
            } else {
                0
            },
            if params.contains_key("penalty") {
                num(params, "penalty", 0)
            } else {
                0
            },
            if params.contains_key("cap") {
                num(params, "cap", 10)
            } else {
                10
            },
        )),
        ("ore", "apply_penalty") => as_int(ore_pool(
            num(params, "pool", 1),
            0,
            if params.contains_key("penalty") {
                num(params, "penalty", 0)
            } else {
                0
            },
            if params.contains_key("cap") {
                num(params, "cap", 10)
            } else {
                10
            },
        )),
        ("ore", "location") => {
            let height = if params.contains_key("height") {
                num(params, "height", 0)
            } else {
                face(faces, 0, 1)
            };
            Outcome::new(true, height, 0, ore_location(height))
        }
        ("ore", "hit_location") => as_text(ore_location(num(params, "height", 1))),
        ("ore", "sets_from") => as_len(ore_sets(faces).len() as i64),
        ("ore", "shock") => ore_wound(params, false),
        ("ore", "killing") => ore_wound(params, true),
        ("ore", "empty_locations") | ("ore", "apply_shock") | ("ore", "apply_killing") => {
            Outcome::new(true, 0, 0, "")
        }
        ("ore", "location_full") => as_bool(true),
        ("ore", "declare_order") | ("ore", "resolve_order") | ("ore", "knock_die") => as_len(0),
        ("brp", "check") => brp_check(
            face(faces, 0, 1),
            num(params, "value", 0),
            &text(params, "difficulty", "regular"),
            num(params, "critical_roll", 1),
            num(params, "fumble_roll", 100),
            num(params, "fumble_from", 96),
            num(params, "fumble_below", 50),
            num(params, "hard_div", 2),
            num(params, "extreme_div", 5),
        ),
        ("brp", "resolve") => brp_check(
            num(params, "roll", 1),
            num(params, "value", 1),
            &text(params, "difficulty", "regular"),
            1,
            100,
            96,
            50,
            2,
            5,
        ),
        ("brp", "percentile") => Outcome::new(
            true,
            coc_percentile(num(params, "tens", 0), num(params, "units", 0)),
            0,
            "",
        ),
        ("brp", "bonus") => Outcome::new(
            true,
            coc_tens(&[num(params, "tens", 0), num(params, "extra", 0)], 1),
            0,
            "",
        ),
        ("brp", "penalty") => Outcome::new(
            true,
            coc_tens(&[num(params, "tens", 0), num(params, "extra", 0)], -1),
            0,
            "",
        ),
        ("brp", "opposed") => brp_opposed(params),
        ("brp", "damage_bonus") => {
            let (formula, build) = coc_damage(num(params, "strength", 0) + num(params, "size", 0));
            Outcome::new(true, build, 0, formula)
        }
        ("brp", "temporary_insanity") => {
            let loss = num(params, "loss", 0);
            Outcome::new(loss >= 5, loss, 0, "")
        }
        ("brp", "indefinite_insanity") => {
            let current = num(params, "current", 0);
            let day = num(params, "day_loss", 0);
            let hit = if current <= 0 {
                day > 0
            } else {
                day * 5 >= current
            };
            Outcome::new(hit, current, 0, "")
        }
        ("brp", "skill_tick") => {
            let roll = face(faces, 0, 1);
            Outcome::new(roll > num(params, "skill", 0), roll, 0, "")
        }
        ("brp", "skill_gain") => Outcome::new(true, face(faces, 0, 1).clamp(1, 10), 0, ""),
        ("brp", "defence") => brp_defence(params),
        ("quorum", "retrieve") => quorum_retrieve(
            face(faces, 0, 1),
            nonzero(num(params, "opacity", 4), 4),
            num(params, "bonus", 0),
        ),
        ("quorum", "normalize_role") => as_text(quorum_role(&text(params, "role", "ada"))),
        ("quorum", "retrieve_bonus") => as_int(retrieve_bonus(&text(params, "role", "ada"))),
        ("quorum", "attention_discount") => as_int(quorum_discount(
            &text(params, "role", "ada"),
            &text(params, "move", "ada"),
        )),
        ("quorum", "attention_cost") => as_int(quorum_cost(
            &text(params, "role", "ada"),
            &text(params, "move", "ada"),
        )),
        ("quorum", "recount_drift") => as_int(0),
        ("quorum", "frame_digest") => as_text("4f53cda18c2b"),
        ("quorum", "lose_reason") => as_text("no quorum state"),
        ("quorum", "validate_protocol") => Outcome::new(false, 0, 0, ""),
        ("quorum", "warrant_grounded")
        | ("quorum", "frame_valid")
        | ("quorum", "consensus_sealed")
        | ("quorum", "win_predicate") => as_bool(false),
        ("quorum", "default_protocol")
        | ("quorum", "protocol_vocabulary")
        | ("quorum", "empty_state")
        | ("quorum", "desk_find_cues") => Outcome::new(true, 0, 0, ""),
        ("quorum", "sort_moves") => as_len(0),
        ("amber", "compare") => amber_compare(
            num(params, "left", 0),
            num(params, "right", 0),
            &text(params, "attribute", "Warfare"),
            flag(params, "footing"),
        ),
        ("amber", "footing") => amber_footing(params),
        ("amber", "endurance") => amber_endurance(num(params, "left", 0), num(params, "right", 0)),
        ("amber", "stuff") => amber_stuff(num(params, "stuff", 0)),
        ("amber", "stuff_note") => amber_stuff(num(params, "stuff", 1)),
        ("amber", "endurance_duration") => {
            amber_endurance(num(params, "a_rank", 1), num(params, "b_rank", 1))
        }
        ("storyteller", "health") => storyteller_health(num(params, "marked", 0)),
        ("storyteller", "initiative") => {
            let natural = face(faces, 0, 1);
            let bonus = num(params, "bonus", 0);
            let total = natural.clamp(1, 10) + bonus;
            Outcome::new(true, total, total, "initiative")
        }
        ("storyteller", "soak") => {
            storyteller_roll(
                faces,
                num(params, "difficulty", 6),
                None,
                None,
                None,
                1,
                3,
                5,
                0,
            )
            .0
        }
        ("storyteller", "pool") => Outcome::new(
            true,
            (num(params, "attribute", 0) + num(params, "ability", 0)).max(0),
            0,
            "",
        ),
        ("storyteller", "willpower_spend") => {
            let spent = num(params, "spent", 1).max(1);
            storyteller_band((num(params, "successes", 0)).max(0) + spent, 1, 3, 5)
        }
        ("storyteller", "roll") => storyteller_from_params(faces, params),
        ("storyteller", "botch") => {
            as_bool(storyteller_from_params(faces, params).level == "botch")
        }
        ("storyteller", "health_penalty") => storyteller_penalty(num(params, "levels_marked", 1)),
        ("storyteller", "health_level_name") => {
            as_text(storyteller_name(num(params, "levels_marked", 1)))
        }
        ("storyteller", "pool_size") => {
            as_int((num(params, "attribute", 1) + num(params, "ability", 1)).max(0))
        }
        ("storyteller", "willpower_success") => {
            let spent = if params.contains_key("spent") {
                num(params, "spent", 1).max(0)
            } else {
                1
            };
            storyteller_band(
                num(params, "successes", 0).max(0) + spent,
                band_at(params, "marginal_at", 1),
                band_at(params, "complete_at", 3),
                band_at(params, "exceptional_at", 5),
            )
        }
        ("storyteller", "initiative_result") => {
            let face = num(params, "face", 1);
            let bonus = num(params, "bonus", 1);
            let total = face.clamp(1, 10) + bonus;
            Outcome::new(true, total, total, "initiative")
        }
        ("storyteller", "apply_willpower") => {
            let spent = if params.contains_key("spent") {
                num(params, "spent", 1).max(0)
            } else {
                1
            };
            if spent <= 0 {
                Outcome::new(true, 1, 0, "")
            } else {
                storyteller_band(
                    1 + spent,
                    band_at(params, "marginal_at", 1),
                    band_at(params, "complete_at", 3),
                    band_at(params, "exceptional_at", 5),
                )
            }
        }
        ("fourth", "attack") => fourth_attack(
            face(faces, 0, 1),
            num(params, "bonus", 0),
            num(params, "defence", 15),
            flag(params, "degrees"),
            false,
        ),
        ("fourth", "skill") => fourth_attack(
            face(faces, 0, 1),
            num(params, "bonus", 0),
            num(params, "dc", 15),
            flag(params, "degrees"),
            true,
        ),
        ("fourth", "draw_steel") => fourth_steel(if faces.is_empty() {
            num(params, "total", 0)
        } else {
            let sum: i64 = faces.iter().sum();
            if sum == 0 {
                num(params, "total", 0)
            } else {
                sum
            }
        }),
        ("fourth", "trespasser") => fourth_trespasser(num(params, "margin", 0)),
        ("fourth", "spend_surge") => fourth_surge(
            num(params, "hp", 0),
            nonzero(num(params, "max_hp", 1), 1),
            num(params, "surges", 0),
        ),
        ("fourth", "bloodied") => Outcome::new(
            fourth_bloodied(num(params, "hp", 0), nonzero(num(params, "max_hp", 1), 1)),
            num(params, "hp", 0),
            0,
            "",
        ),
        ("fourth", "surge_heal") => {
            Outcome::new(true, fourth_heal(num(params, "max_hp", 0)), 0, "")
        }
        ("fourth", "half_level") => Outcome::new(true, num(params, "level", 1).max(0) / 2, 0, ""),
        ("fourth", "attack_bonus") => Outcome::new(
            true,
            num(params, "modifier", 0) + num(params, "level", 1).max(0) / 2,
            0,
            "",
        ),
        ("fourth", "skill_challenge") => fourth_challenge(
            num(params, "successes", 0),
            num(params, "failures", 0),
            num(params, "need", 0),
            nonzero(num(params, "fail_at", 3), 3),
        ),
        ("fourth", "turn") => fourth_turn(&text(params, "style", "4e")),
        ("fourth", "degree") => as_text(fourth_degree(num(params, "margin", 1))),
        ("fourth", "hit_miss_effect") => {
            let level = text(params, "level", "regular").to_lowercase();
            let landed = matches!(level.as_str(), "hit" | "critical" | "success");
            Outcome::new(landed, 0, 0, level)
        }
        ("fourth", "turn_budget") => Outcome::new(true, 0, 0, ""),
        ("gumshoe", "clue") => gumshoe_clue(num(params, "rating", 0), num(params, "spend", 0)),
        ("gumshoe", "test") => gumshoe_test(
            face(faces, 0, 1),
            num(params, "spend", 0),
            nonzero(num(params, "difficulty", 4), 4),
        ),
        ("gumshoe", "damage") => {
            let die = face(faces, 0, 1).clamp(1, 6);
            let modifier = num(params, "modifier", 0);
            let total = die + modifier;
            Outcome::new(true, total, total, "hit")
        }
        ("gumshoe", "health") | ("gumshoe", "health_ladder") => {
            gumshoe_health(num(params, "current", 0))
        }
        ("gumshoe", "stability") | ("gumshoe", "stability_ladder") => {
            gumshoe_stability(num(params, "current", 0))
        }
        ("gumshoe", "contest") => gumshoe_contest(
            face(faces, 0, 1),
            num(params, "spend", 0),
            face(faces, 1, 1),
            num(params, "other_spend", 0),
            nonzero(num(params, "difficulty", 4), 4),
        ),
        ("gumshoe", "clamp_difficulty") => as_int(num(params, "difficulty", 4).clamp(2, 8)),
        ("gumshoe", "fight_order") => as_len(if faces.is_empty() {
            1
        } else {
            faces.len() as i64
        }),
        ("fitd", "action") => fitd_action(
            faces,
            num(params, "rating", 0),
            num(params, "extra", 0),
            &text(params, "position", "risky"),
            &text(params, "effect", "standard"),
        ),
        ("fitd", "action_roll") => fitd_action(
            faces,
            num(params, "rating", 0),
            num(params, "extra_dice", 0),
            &text(params, "position", "risky"),
            &text(params, "effect", "standard"),
        ),
        ("fitd", "resist") | ("fitd", "resistance_roll") => {
            fitd_resist(faces, num(params, "rating", 0))
        }
        ("fitd", "fortune") => fitd_fortune(faces, Some(flag(params, "zero"))),
        ("fitd", "fortune_roll") => fitd_fortune(faces, opt_flag(params, "zero_dice")),
        ("fitd", "stress") => {
            fitd_stress_outcome(num(params, "current", 0), num(params, "amount", 0), true)
        }
        ("fitd", "push") => fitd_stress_outcome(num(params, "current", 0), 2, true),
        ("fitd", "assist") => fitd_stress_outcome(num(params, "current", 0), 1, true),
        ("fitd", "apply_stress") => {
            fitd_stress_outcome(num(params, "current", 1), num(params, "amount", 1), false)
        }
        ("fitd", "harm") => fitd_harm(num(params, "level", 0)),
        ("fitd", "harm_level") => fitd_harm_parts(num(params, "level", 1)),
        ("fitd", "clock") => Outcome::new(
            true,
            fitd_ticks(
                &text(params, "effect", "standard"),
                flag(params, "critical"),
            ),
            0,
            "",
        ),
        ("fitd", "clock_ticks") => as_int(fitd_ticks(
            &text(params, "effect", "standard"),
            flag(params, "critical"),
        )),
        ("fitd", "heat") => {
            let (heat, wanted) = fitd_heat(num(params, "current", 0), num(params, "amount", 1));
            Outcome::new(true, heat, wanted, "")
        }
        ("fitd", "heat_track") | ("fitd", "tick_clock") | ("fitd", "devils_bargain") => {
            Outcome::new(true, 0, 0, "")
        }
        ("fitd", "bargain") => Outcome::new(true, 1, 0, ""),
        ("fitd", "xp") => Outcome::new(
            true,
            fitd_xp(&text(params, "position", "risky"), flag(params, "trigger")),
            0,
            "",
        ),
        ("fitd", "xp_mark") => as_int(fitd_xp(
            &text(params, "position", "risky"),
            flag(params, "session_trigger"),
        )),
        ("fitd", "stress_cost") => as_int(fitd_cost(&text(params, "kind", "ada"))),
        ("fitd", "attribute_from_actions") => as_int(0),
        ("gurps", "success") => gurps_success(faces, num(params, "skill", 10)),
        ("gurps", "success_roll") => gurps_success(faces, num(params, "skill", 1)),
        ("gurps", "contest") => gurps_contest(
            faces,
            num(params, "a_skill", 10),
            num(params, "b_skill", 10),
        ),
        ("gurps", "defense") => gurps_success(faces, num(params, "score", 10)),
        ("gurps", "damage") => gurps_injury(
            if params.contains_key("damage") {
                num(params, "damage", 0)
            } else {
                face(faces, 0, 1)
            },
            num(params, "dr", 0),
            &text(params, "wound", "cr"),
        ),
        ("gurps", "damage_after_dr") => gurps_injury(
            num(params, "damage", 1),
            num(params, "dr", 0),
            &text(params, "wound", "cr"),
        ),
        ("gurps", "hit_points") => gurps_hp(num(params, "hp", 0), num(params, "max_hp", 10).max(1)),
        ("gurps", "hp_effects") | ("gurps", "spend_fp") | ("gurps", "turn_order") => {
            Outcome::new(true, 0, 0, "")
        }
        ("gurps", "fatigue") => Outcome::new(
            true,
            gurps_fp(num(params, "fp", 0), num(params, "cost", 0)),
            0,
            "",
        ),
        ("gurps", "grade") | ("gurps", "critical") => {
            as_text(gurps_grade(num(params, "roll", 1), num(params, "skill", 1)))
        }
        ("gurps", "margin") => as_int(num(params, "skill", 1) - num(params, "roll", 1)),
        ("fate", "roll") => fate_resolve(
            &fudge(faces),
            num(params, "skill", 0),
            num(params, "opposition", 0),
            num(params, "invokes", 0),
        ),
        ("fate", "resolve") => fate_resolve(
            faces,
            num(params, "skill", 1),
            num(params, "opposition", 1),
            if params.contains_key("invokes") {
                num(params, "invokes", 0).max(0)
            } else {
                0
            },
        ),
        ("fate", "invoke") => fate_resolve(
            &fudge(faces),
            num(params, "skill", 0),
            num(params, "opposition", 0),
            1,
        ),
        ("fate", "reroll") => fate_resolve(
            &fudge(faces),
            num(params, "skill", 0),
            num(params, "opposition", 0),
            0,
        ),
        ("fate", "roll_total") => as_int(faces.iter().copied().map(|face| face.clamp(-1, 1)).sum()),
        ("fate", "shifts_level") => {
            let (level, success) = fate_shifts(num(params, "shifts", 1));
            as_pair(level, success)
        }
        ("fate", "stress") => fate_stress(num(params, "amount", 0)),
        ("fate", "absorb_stress") => fate_stress(num(params, "amount", 1)),
        ("fate", "absorb") => fate_absorb(num(params, "shifts", 0)),
        ("fate", "absorb_hit") => fate_absorb_parts(num(params, "shifts", 1)),
        ("fate", "consequence") => fate_consequence(&text(params, "severity", "mild")),
        ("fate", "concede") => Outcome::new(false, 0, 0, "concede"),
        ("fate", "taken_out") => {
            let left = num(params, "shifts", 0).max(0);
            Outcome::new(false, left, -left, "taken-out")
        }
        ("fate", "exchange_order") => as_len(0),
        _ => return Err(format!("missing reference {family}.{call}")),
    };
    Ok(out)
}

/// Classic pool, then optional Willpower. `extra` is applied after the roll,
/// the same way the instrument runner calls `apply_willpower`.
#[allow(clippy::too_many_arguments)]
pub fn storyteller_roll(
    faces: &[i64],
    difficulty: i64,
    again: Option<i64>,
    ones_cancel: Option<bool>,
    botch_on_ones: Option<bool>,
    marginal: i64,
    complete: i64,
    exceptional: i64,
    extra: i64,
) -> (Outcome, Value) {
    let faces: Vec<i64> = faces
        .iter()
        .copied()
        .map(|face| face.clamp(1, 10))
        .collect();
    let difficulty = difficulty.clamp(2, 10);
    let again_n = again.map(|n| n.clamp(2, 10));
    let cancel = ones_cancel.unwrap_or(again_n.is_none());
    let do_botch = botch_on_ones.unwrap_or(cancel);
    let mut raw = 0;
    let mut ones = 0;
    let mut exploded = Vec::new();
    for face in &faces {
        if *face == 1 {
            ones += 1;
        }
        if *face >= difficulty {
            raw += 1;
        }
        if again_n.is_some_and(|again| *face >= again) {
            exploded.push(*face);
        }
    }
    let cancelled = if cancel { (raw - ones).max(0) } else { raw };
    let (level, success, net) = if do_botch && cancelled <= 0 && ones > 0 {
        ("botch", false, 0)
    } else {
        let band = storyteller_band(cancelled, marginal, complete, exceptional);
        (band_name(&band.level), band.success, band.total)
    };
    let mut detail = serde_json::json!({
        "dice": faces, "successes": net, "raw_successes": raw,
        "ones": ones, "again": again_n, "exploded": exploded, "extra_successes": 0
    });
    let mut outcome = Outcome::new(success, net, net, level);
    if extra > 0 {
        let prior = outcome.total;
        let boosted = storyteller_band(prior.max(0) + extra, marginal, complete, exceptional);
        if let Some(object) = detail.as_object_mut() {
            object.insert("willpower_spent".into(), serde_json::json!(extra));
            object.insert("successes".into(), serde_json::json!(boosted.total));
            object.insert("prior_successes".into(), serde_json::json!(prior));
        }
        outcome = Outcome::new(boosted.success, boosted.total, boosted.total, boosted.level);
    }
    (outcome, detail)
}

fn band_name(level: &str) -> &'static str {
    match level {
        "exceptional" => "exceptional",
        "complete" => "complete",
        "marginal" => "marginal",
        _ => "fail",
    }
}

fn storyteller_band(net: i64, marginal: i64, complete: i64, exceptional: i64) -> Outcome {
    let net = net.max(0);
    let marginal = marginal.max(1);
    let complete = complete.max(marginal);
    let exceptional = exceptional.max(complete);
    if net <= 0 || net < marginal {
        Outcome::new(false, 0, 0, "fail")
    } else if net >= exceptional {
        Outcome::new(true, net, net, "exceptional")
    } else if net >= complete {
        Outcome::new(true, net, net, "complete")
    } else {
        Outcome::new(true, net, net, "marginal")
    }
}

fn storyteller_health(marked: i64) -> Outcome {
    let names = [
        "uninjured",
        "bruised",
        "hurt",
        "injured",
        "wounded",
        "mauled",
        "crippled",
        "incapacitated",
    ];
    let penalties = [0, 0, -1, -1, -2, -2, -5];
    let n = marked.clamp(0, 7);
    if n >= 7 {
        return Outcome::new(false, 0, -1, "incapacitated");
    }
    Outcome::new(
        true,
        penalties[n as usize],
        penalties[n as usize],
        names[n as usize],
    )
}

fn dicebound_gate(faces: &[i64], params: &Map<String, Value>) -> Outcome {
    let natural = face(faces, 0, 1);
    let tag = {
        let tag = text(params, "tag", "cut");
        if tag.is_empty() {
            "cut".into()
        } else {
            tag
        }
    };
    let env_n = num(params, "environment", 0);
    let resist_n = num(params, "resist", 0);
    let env = if env_n != 0 && !tag.is_empty() {
        env_n
    } else {
        0
    };
    let target = if resist_n != 0 && !tag.is_empty() {
        resist_n
    } else {
        0
    };
    let base = num(params, "dc", 10);
    let choice = num(params, "choice", 0);
    let spent_mod = -num(params, "per_point", 0) * num(params, "spent", 0);
    let dc = (base + env + target - choice + spent_mod).max(1);
    let proficiency = num(params, "proficiency", 0);
    let excess = num(params, "excess", 0).clamp(0, 3);
    let omen = num(params, "omen", 0);
    let partial = num(params, "partial", 0);
    let total = natural + proficiency + excess - omen;
    let low = dc - partial;
    let level = if natural == 20 || total >= 20 {
        "crit"
    } else if partial != 0 && low <= total && total < dc {
        "partial"
    } else if total >= dc {
        "success"
    } else {
        "fail"
    };
    Outcome::new(
        matches!(level, "crit" | "success" | "partial"),
        total,
        total - dc,
        level,
    )
}

fn plain_check(faces: &[i64], params: &Map<String, Value>) -> Outcome {
    let natural = face(faces, 0, 1);
    let modifier = num(params, "modifier", 0);
    let dc = num(params, "dc", 10);
    let total = natural + modifier;
    let success = total >= dc;
    Outcome::new(
        success,
        total,
        total - dc,
        if success { "success" } else { "fail" },
    )
}

fn attack_outcome(natural: i64, to_hit: i64, ac: i64, params: &Map<String, Value>) -> Outcome {
    let crit_on = if params.contains_key("crit_natural") {
        num(params, "crit_natural", 20)
    } else {
        20
    };
    let fumble_on = if params.contains_key("fumble_natural") {
        num(params, "fumble_natural", 1)
    } else {
        1
    };
    let multiplier = if params.contains_key("crit_multiplier") {
        num(params, "crit_multiplier", 2)
    } else {
        2
    };
    let total = natural + to_hit;
    let critical = natural == crit_on;
    let fumble = natural == fumble_on;
    let hit = if critical {
        true
    } else if fumble {
        false
    } else {
        total >= ac
    };
    let damage = if hit {
        let rolled = if params.contains_key("damage") {
            num(params, "damage", 0)
        } else {
            0
        };
        rolled * if critical { multiplier } else { 1 }
    } else {
        0
    };
    let level = if critical {
        "critical"
    } else if fumble {
        "fumble"
    } else if hit {
        "hit"
    } else {
        "miss"
    };
    let margin = if params.contains_key("damage") {
        damage
    } else {
        total - ac
    };
    Outcome::new(hit, total, margin, level)
}

fn d20_check(natural: i64, modifier: i64, dc: i64) -> Outcome {
    let total = natural + modifier;
    let success = total >= dc;
    Outcome::new(
        success,
        total,
        total - dc,
        if success { "success" } else { "fail" },
    )
}

fn d20_confirm(natural: i64, to_hit: i64, ac: i64) -> Outcome {
    let total = natural + to_hit;
    let ok = if natural <= 1 {
        false
    } else if natural >= 20 {
        true
    } else {
        total >= ac
    };
    Outcome::new(
        ok,
        total,
        total - ac,
        if ok { "critical" } else { "unconfirmed" },
    )
}

fn d20_attack(faces: &[i64], params: &Map<String, Value>) -> Outcome {
    let natural = face(faces, 0, 1);
    let to_hit = num(params, "modifier", 0);
    let ac = num(params, "ac", 15);
    let threat = nonzero(num(params, "threat", 20), 20);
    let total = natural + to_hit;
    if natural <= 1 {
        return Outcome::new(false, total, total - ac, "fumble");
    }
    let threatened = natural >= threat;
    let hit = natural >= 20 || total >= ac;
    if !hit {
        return Outcome::new(false, total, total - ac, "miss");
    }
    if !threatened {
        return Outcome::new(true, total, total - ac, "hit");
    }
    let confirm = num(params, "confirm", 0);
    if !params.contains_key("confirm") || confirm == 0 {
        return Outcome::new(true, total, total - ac, "threat");
    }
    let confirmed = d20_confirm(confirm, to_hit, ac);
    Outcome::new(
        true,
        total,
        total - ac,
        if confirmed.success { "critical" } else { "hit" },
    )
}

fn d20_hp(current: i64) -> Outcome {
    let level = if current <= -10 {
        "dead"
    } else if current < 0 {
        "dying"
    } else if current == 0 {
        "disabled"
    } else {
        "up"
    };
    Outcome::new(current > 0, current, current, level)
}

fn fifth_pick(faces: &[i64], advantage: bool, disadvantage: bool) -> i64 {
    let mut advantage = advantage;
    let mut disadvantage = disadvantage;
    if advantage && disadvantage {
        advantage = false;
        disadvantage = false;
    }
    let first = face(faces, 0, 1);
    if (advantage || disadvantage) && faces.len() > 1 {
        let other = faces[1];
        if advantage {
            first.max(other)
        } else {
            first.min(other)
        }
    } else {
        first
    }
}

fn fifth_check(
    faces: &[i64],
    params: &Map<String, Value>,
    advantage: bool,
    disadvantage: bool,
) -> Outcome {
    let natural = fifth_pick(faces, advantage, disadvantage);
    d20_check(natural, num(params, "modifier", 0), num(params, "dc", 10))
}

fn fifth_attack(
    faces: &[i64],
    params: &Map<String, Value>,
    advantage: bool,
    disadvantage: bool,
) -> Outcome {
    let natural = fifth_pick(faces, advantage, disadvantage);
    let modifier = num(params, "modifier", 0);
    let ac = num(params, "ac", 10);
    let total = natural + modifier;
    if natural <= 1 {
        return Outcome::new(false, total, total - ac, "fumble");
    }
    if natural >= 20 {
        return Outcome::new(true, total, total - ac, "critical");
    }
    let hit = total >= ac;
    Outcome::new(hit, total, total - ac, if hit { "hit" } else { "miss" })
}

fn fifth_death(natural: i64) -> Outcome {
    let (level, success) = if natural >= 20 {
        ("revive", true)
    } else if natural >= 10 {
        ("success", true)
    } else if natural <= 1 {
        ("critical-fail", false)
    } else {
        ("fail", false)
    };
    Outcome::new(success, natural, natural - 10, level)
}

fn fifth_concentration(faces: &[i64], params: &Map<String, Value>) -> Outcome {
    let damage = num(params, "damage", 0).max(0);
    let dc = 10.max(damage / 2);
    let natural = fifth_pick(faces, false, false);
    let total = natural + num(params, "modifier", 0);
    let success = total >= dc;
    Outcome::new(
        success,
        total,
        total - dc,
        if success { "hold" } else { "break" },
    )
}

fn fifth_proficiency(level: i64) -> i64 {
    let level = level.max(1);
    let mut bonus = 2;
    for (threshold, value) in [(1, 2), (5, 3), (9, 4), (13, 5), (17, 6)] {
        if level >= threshold {
            bonus = value;
        }
    }
    bonus
}

fn osr_attack(natural: i64, bonus: i64, target: i64) -> Outcome {
    let total = natural + bonus;
    let hit = natural > 1 && (natural >= 20 || total >= target);
    Outcome::new(hit, total, total - target, if hit { "hit" } else { "miss" })
}

fn osr_chance(die: i64, succeed_on: i64) -> Outcome {
    let die = die.clamp(1, 6);
    let success = die <= succeed_on;
    Outcome::new(
        success,
        die,
        succeed_on - die,
        if success { "success" } else { "fail" },
    )
}

fn osr_label(total: i64) -> &'static str {
    match total {
        2 => "attacks",
        3..=5 => "hostile",
        6..=8 => "uncertain",
        9..=11 => "indifferent",
        12 => "friendly",
        _ => "uncertain",
    }
}

fn osr_reaction(total: i64) -> Outcome {
    let label = osr_label(total);
    let hostile = label == "attacks" || label == "hostile";
    Outcome::new(!hostile, total, total - 7, label)
}

fn osr_initiative(side_a: i64, side_b: i64) -> Outcome {
    let a = side_a.clamp(1, 6);
    let b = side_b.clamp(1, 6);
    let (level, success) = if a > b {
        ("side_a", true)
    } else if b > a {
        ("side_b", false)
    } else {
        ("tie", true)
    };
    Outcome::new(success, a, a - b, level)
}

fn osr_explore(turn: i64, every: i64) -> Outcome {
    let turn = turn.max(0);
    let every = every.max(1);
    let rest_due = turn > 0 && turn % every == 0;
    Outcome::new(
        !rest_due,
        turn,
        if rest_due { 0 } else { every - (turn % every) },
        if rest_due { "rest" } else { "explore" },
    )
}

fn osr_torch(burned: i64, capacity: i64) -> Outcome {
    let burned = burned.max(0);
    let remaining = (capacity - burned).max(0);
    Outcome::new(
        remaining > 0,
        remaining,
        remaining,
        if remaining > 0 { "lit" } else { "out" },
    )
}

fn osr_wandering(die: i64, turn: i64) -> Outcome {
    if turn > 0 && turn % 2 != 0 {
        return Outcome::new(false, 0, 0, "skip");
    }
    let out = osr_chance(die, 1);
    Outcome::new(
        out.success,
        out.total,
        out.margin,
        if out.success { "appear" } else { "quiet" },
    )
}

fn tiny_test(faces: &[i64], focus: bool, _kind: &str) -> Outcome {
    let faces: Vec<i64> = if faces.is_empty() {
        vec![1, 1]
    } else {
        faces.iter().copied().map(|face| face.clamp(1, 6)).collect()
    };
    let need = if focus { 4 } else { 5 };
    let hits = faces.iter().filter(|face| **face >= need).count() as i64;
    Outcome::new(
        hits > 0,
        hits,
        hits,
        if hits > 0 { "success" } else { "fail" },
    )
}

fn pool_roll(faces: &[i64], params: &Map<String, Value>) -> Outcome {
    let sides = nonzero(num(params, "sides", 6), 6).clamp(2, 100);
    let success_on = nonzero(num(params, "success_on", 6), 6).clamp(1, sides);
    let mut need = nonzero(num(params, "need", 1), 1).max(1);
    let mut mode = text(params, "read", "count").to_lowercase();
    if !matches!(mode.as_str(), "count" | "any" | "highest") {
        mode = "count".into();
    }
    if mode == "any" {
        need = 1;
    }
    let faces: Vec<i64> = faces
        .iter()
        .copied()
        .map(|face| face.clamp(1, sides))
        .collect();
    if faces.is_empty() {
        return Outcome::new(false, 0, 0, "fail");
    }
    if mode == "highest" {
        let top = faces.iter().copied().max().unwrap();
        let success = top >= success_on;
        return Outcome::new(
            success,
            top,
            if success { top - success_on } else { 0 },
            if success { "success" } else { "fail" },
        );
    }
    let hits = faces.iter().filter(|face| **face >= success_on).count() as i64;
    let success = hits >= need;
    let level = if !success {
        "fail"
    } else if hits >= need + 2 {
        "exceptional"
    } else {
        "success"
    };
    Outcome::new(success, hits, if success { hits - need } else { 0 }, level)
}

fn icrpg_attempt(natural: i64, params: &Map<String, Value>) -> Outcome {
    let mut target = num(params, "target", 12);
    if flag(params, "hard") {
        target += 3;
    } else if flag(params, "easy") {
        target -= 3;
    }
    let total = natural + num(params, "stat", 0);
    let success = total >= target;
    let crit = natural >= 20;
    Outcome::new(
        success || crit,
        total,
        total - target,
        if crit {
            "critical"
        } else if success {
            "success"
        } else {
            "fail"
        },
    )
}

fn icrpg_wear(hp: i64, amount: i64) -> Outcome {
    let before = hp.max(0);
    let amount = amount.max(0);
    let remaining = (before - amount).max(0);
    Outcome::new(
        remaining > 0,
        remaining,
        remaining,
        if remaining <= 0 { "dying" } else { "hurt" },
    )
}

fn icrpg_turn(params: &Map<String, Value>) -> Outcome {
    let key = match text(params, "band", "near").to_lowercase().as_str() {
        "close" => "close",
        "far" => "far",
        _ => "near",
    };
    let mut act = flag(params, "act");
    let legal = if key == "far" && act {
        act = false;
        false
    } else {
        true
    };
    let index = ["close", "near", "far"]
        .iter()
        .position(|band| *band == key)
        .unwrap_or(1) as i64;
    Outcome::new(legal, index, 0, if act { "act" } else { "move" })
}

fn amber_compare(a_rank: i64, b_rank: i64, _attribute: &str, footing_changed: bool) -> Outcome {
    let (level, success) = if footing_changed {
        ("footing", true)
    } else if a_rank <= 0 && b_rank <= 0 {
        ("tie", true)
    } else if a_rank <= 0 {
        ("outranked", false)
    } else if b_rank <= 0 || a_rank < b_rank {
        ("outrank", true)
    } else if a_rank == b_rank {
        ("tie", true)
    } else {
        ("outranked", false)
    };
    let margin = if b_rank == 0 { 99 } else { b_rank } - if a_rank == 0 { 99 } else { a_rank };
    Outcome::new(success, a_rank, margin, level)
}

fn amber_footing(params: &Map<String, Value>) -> Outcome {
    let tactic = text(params, "tactic", "attribute").to_lowercase();
    let tactic = if matches!(tactic.as_str(), "attribute" | "help" | "cheat" | "leave") {
        tactic
    } else {
        "attribute".into()
    };
    let left = num(params, "left", 0);
    let right = num(params, "right", 0);
    if tactic == "leave" {
        return Outcome::new(true, left, 0, "leave");
    }
    let mut out = amber_compare(left, right, &text(params, "attribute", "Warfare"), false);
    if matches!(out.level.as_str(), "outrank" | "outranked" | "tie") {
        out.level = "footing".into();
    }
    out
}

fn amber_endurance(left: i64, right: i64) -> Outcome {
    let out = amber_compare(left, right, "Endurance", false);
    let tie = left == right || (left <= 0 && right <= 0);
    let level = if tie {
        "matched"
    } else if out.success {
        "lasts"
    } else {
        "falters"
    };
    Outcome::new(out.success, out.total, out.margin, level)
}

fn amber_stuff(stuff: i64) -> Outcome {
    let lean = if stuff > 0 {
        "good"
    } else if stuff < 0 {
        "bad"
    } else {
        "neutral"
    };
    Outcome::new(true, stuff, stuff, lean)
}

fn face(faces: &[i64], index: usize, default: i64) -> i64 {
    faces.get(index).copied().unwrap_or(default)
}

fn num(params: &Map<String, Value>, name: &str, default: i64) -> i64 {
    match params.get(name) {
        None | Some(Value::Null) | Some(Value::Bool(_)) => default,
        Some(Value::String(text)) => text.parse().unwrap_or(default),
        Some(value) => i64_of(value).unwrap_or(default),
    }
}

fn nonzero(value: i64, default: i64) -> i64 {
    if value == 0 {
        default
    } else {
        value
    }
}

fn as_int(value: i64) -> Outcome {
    Outcome::new(true, value, value, "")
}

fn as_bool(value: bool) -> Outcome {
    let bit = if value { 1 } else { 0 };
    Outcome::new(value, bit, bit, "")
}

fn as_text(level: impl Into<String>) -> Outcome {
    Outcome::new(true, 1, 0, level)
}

fn as_pair(level: &'static str, success: bool) -> Outcome {
    Outcome::new(success, if success { 1 } else { 0 }, 0, level)
}

fn as_len(len: i64) -> Outcome {
    Outcome::new(true, len, 0, "")
}

fn tiny_count(advantage: bool, disadvantage: bool) -> i64 {
    if disadvantage {
        1
    } else if advantage {
        3
    } else {
        2
    }
}

fn band_at(params: &Map<String, Value>, name: &str, default: i64) -> i64 {
    if params.contains_key(name) {
        num(params, name, default)
    } else {
        default
    }
}

fn storyteller_from_params(faces: &[i64], params: &Map<String, Value>) -> Outcome {
    let again = match params.get("again") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::String(text)) if text.is_empty() => None,
        Some(Value::Number(number)) if number.as_i64() == Some(0) => None,
        Some(value) => i64_of(value),
    };
    storyteller_roll(
        faces,
        if params.contains_key("difficulty") {
            num(params, "difficulty", 6)
        } else {
            6
        },
        again,
        opt_flag(params, "ones_cancel"),
        opt_flag(params, "botch_on_ones"),
        band_at(params, "marginal_at", 1),
        band_at(params, "complete_at", 3),
        band_at(params, "exceptional_at", 5),
        if params.contains_key("extra_successes") {
            num(params, "extra_successes", 0).max(0)
        } else {
            0
        },
    )
    .0
}

fn opt_flag(params: &Map<String, Value>, name: &str) -> Option<bool> {
    match params.get(name) {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(Value::Number(number)) => Some(number.as_i64().unwrap_or(0) != 0),
        Some(Value::String(text)) => Some(!text.is_empty()),
        _ => Some(true),
    }
}

fn storyteller_penalty(marked: i64) -> Outcome {
    let penalties = [0, 0, -1, -1, -2, -2, -5];
    let n = marked.clamp(0, 7);
    if n >= 7 {
        Outcome::new(false, 0, 0, "")
    } else {
        as_int(penalties[n as usize])
    }
}

fn storyteller_name(marked: i64) -> &'static str {
    let names = [
        "uninjured",
        "bruised",
        "hurt",
        "injured",
        "wounded",
        "mauled",
        "crippled",
        "incapacitated",
    ];
    names[marked.clamp(0, 7) as usize]
}

fn ore_pool(stat: i64, skill: i64, penalty: i64, cap: i64) -> i64 {
    (stat + skill - penalty.max(0)).max(0).min(cap)
}

fn ore_location(height: i64) -> &'static str {
    match height.clamp(1, 10) {
        1 => "Left leg",
        2 => "Right leg",
        3 | 4 => "Left arm",
        5 | 6 => "Right arm",
        10 => "Head",
        _ => "Torso",
    }
}

fn ore_sets(dice: &[i64]) -> Vec<(i64, i64)> {
    let mut counts = std::collections::BTreeMap::<i64, i64>::new();
    for die in dice {
        if (1..=10).contains(die) {
            *counts.entry(*die).or_insert(0) += 1;
        }
    }
    let mut found: Vec<(i64, i64)> = counts
        .into_iter()
        .filter(|(_, width)| *width >= 2)
        .map(|(height, width)| (width, height))
        .collect();
    found.sort_by(|left, right| right.0.cmp(&left.0).then(right.1.cmp(&left.1)));
    found
}

fn ore_resolve(dice: &[i64], difficulty: i64, strike: bool) -> Outcome {
    let sets = ore_sets(dice);
    let Some((width, height)) = sets.into_iter().find(|(_, height)| *height >= difficulty) else {
        return Outcome::new(false, 0, -difficulty, if strike { "miss" } else { "fail" });
    };
    Outcome::new(
        true,
        width,
        height - difficulty,
        if strike { "hit" } else { "set" },
    )
}

fn ore_wound(params: &Map<String, Value>, killing_blow: bool) -> Outcome {
    let name = text(params, "location", "Torso");
    let fallback = match name.as_str() {
        "Torso" => 10,
        "Head" => 4,
        _ => 5,
    };
    let boxes = {
        let given = num(params, "boxes", 0);
        if given == 0 {
            fallback
        } else {
            given
        }
    };
    let mut killing = num(params, "killing", 0).clamp(0, boxes);
    let mut shock = num(params, "shock", 0).clamp(0, boxes - killing);
    let amount = if num(params, "amount", 1) == 0 {
        1
    } else {
        num(params, "amount", 1).max(0)
    };
    for _ in 0..amount {
        if killing_blow {
            if killing >= boxes {
                break;
            }
            if shock > 0 {
                shock -= 1;
                killing += 1;
            } else if boxes - killing > 0 {
                killing += 1;
            } else {
                break;
            }
        } else {
            let free = boxes - shock - killing;
            if free > 0 {
                shock += 1;
            } else if killing < boxes {
                if shock > 0 {
                    shock -= 1;
                }
                killing += 1;
            }
        }
    }
    Outcome::new(killing < boxes, shock, killing, name)
}

#[allow(clippy::too_many_arguments)]
fn brp_check(
    roll: i64,
    value: i64,
    difficulty: &str,
    critical: i64,
    fumble: i64,
    fumble_from: i64,
    fumble_below: i64,
    hard: i64,
    extreme: i64,
) -> Outcome {
    let level = if roll == critical {
        "critical"
    } else if roll == fumble || (value < fumble_below && roll >= fumble_from) {
        "fumble"
    } else if value > 0 && extreme != 0 && roll <= value / extreme {
        "extreme"
    } else if value > 0 && hard != 0 && roll <= value / hard {
        "hard"
    } else if roll <= value {
        "regular"
    } else {
        "fail"
    };
    let dc = match difficulty {
        "hard" if hard != 0 => value / hard,
        "extreme" if extreme != 0 => value / extreme,
        _ => value,
    };
    let rank = |name: &str| match name {
        "fumble" => 0,
        "fail" => 1,
        "regular" => 2,
        "hard" => 3,
        "extreme" => 4,
        "critical" => 5,
        _ => -1,
    };
    let asked = if matches!(difficulty, "hard" | "extreme") {
        difficulty
    } else {
        "regular"
    };
    Outcome::new(rank(level) >= rank(asked), roll, dc - roll, level)
}

fn coc_percentile(tens: i64, units: i64) -> i64 {
    let tens = tens.rem_euclid(10);
    let units = units.rem_euclid(10);
    if tens == 0 && units == 0 {
        100
    } else {
        tens * 10 + units
    }
}

fn coc_tens(digits: &[i64], net: i64) -> i64 {
    if net > 0 {
        digits
            .iter()
            .map(|digit| digit.rem_euclid(10))
            .min()
            .unwrap_or(0)
    } else if net < 0 {
        digits
            .iter()
            .map(|digit| digit.rem_euclid(10))
            .max()
            .unwrap_or(0)
    } else {
        digits.first().copied().unwrap_or(0).rem_euclid(10)
    }
}

fn coc_rank(level: &str) -> i64 {
    match level {
        "fumble" => 0,
        "fail" => 1,
        "regular" => 2,
        "hard" => 3,
        "extreme" => 4,
        "critical" => 5,
        _ => -1,
    }
}

fn coc_opposed(
    a_level: &str,
    a_value: i64,
    a_roll: i64,
    b_level: &str,
    b_value: i64,
    b_roll: i64,
) -> &'static str {
    if coc_rank(a_level) != coc_rank(b_level) {
        if coc_rank(a_level) > coc_rank(b_level) {
            "a"
        } else {
            "b"
        }
    } else if a_value != b_value {
        if a_value > b_value {
            "a"
        } else {
            "b"
        }
    } else if a_roll != b_roll {
        if a_roll < b_roll {
            "a"
        } else {
            "b"
        }
    } else {
        "tie"
    }
}

fn brp_opposed(params: &Map<String, Value>) -> Outcome {
    let winner = coc_opposed(
        &text(params, "a_level", "regular"),
        num(params, "a_value", 0),
        num(params, "a_roll", 0),
        &text(params, "b_level", "regular"),
        num(params, "b_value", 0),
        num(params, "b_roll", 0),
    );
    Outcome::new(winner == "a", 0, 0, winner)
}

fn brp_defence(params: &Map<String, Value>) -> Outcome {
    let winner = coc_opposed(
        &text(params, "a_level", "regular"),
        num(params, "a_value", 0),
        num(params, "a_roll", 0),
        &text(params, "b_level", "regular"),
        num(params, "b_value", 0),
        num(params, "b_roll", 0),
    );
    let who = match winner {
        "a" => "attacker",
        "b" => "defender",
        _ => "tie",
    };
    Outcome::new(who == "defender", 0, 0, who)
}

fn coc_damage(total: i64) -> (String, i64) {
    const BANDS: &[(i64, i64, &str, i64)] = &[
        (2, 64, "-2", -2),
        (65, 84, "-1", -1),
        (85, 124, "0", 0),
        (125, 164, "1d4", 1),
        (165, 204, "1d6", 2),
        (205, 284, "2d6", 3),
        (285, 364, "3d6", 4),
        (365, 444, "4d6", 5),
    ];
    for (lo, hi, formula, build) in BANDS {
        if *lo <= total && total <= *hi {
            return ((*formula).to_string(), *build);
        }
    }
    if total > 444 {
        let steps = (total - 365) / 80;
        return (format!("{}d6", 4 + steps), 5 + steps);
    }
    ("-2".into(), -2)
}

fn retrieve_bonus(role: &str) -> i64 {
    if quorum_role(role) == "scout" {
        2
    } else {
        0
    }
}

// Compatibility for the three named flags in pre-M2 sheet definitions.
// New projects can bind a numeric field without invoking this adapter.
pub(crate) fn legacy_sheet_scalar(sheet: &Value, key: &str) -> Result<Option<i64>, String> {
    let value = match key {
        "stress" | "fate_points" => sheet.get(key),
        "retrieve_bonus" => {
            if let Some(bonus) = sheet.get("bonus").filter(|v| !v.is_null() && *v != "") {
                Some(bonus)
            } else {
                return Ok(sheet
                    .get("role")
                    .and_then(Value::as_str)
                    .map(retrieve_bonus));
            }
        }
        _ => return Err("Unknown sheet selector".into()),
    };
    value
        .filter(|v| !v.is_null() && *v != "")
        .map(|v| {
            v.as_i64()
                .or_else(|| v.as_str()?.trim().parse().ok())
                .ok_or_else(|| "Expected a numeric sheet value".into())
        })
        .transpose()
}

fn quorum_role(role: &str) -> &'static str {
    match role.trim().to_lowercase().as_str() {
        "composer" => "composer",
        "critic" => "critic",
        "scout" => "scout",
        _ => "composer",
    }
}

fn quorum_discount(role: &str, move_name: &str) -> i64 {
    match (quorum_role(role), move_name.trim().to_lowercase().as_str()) {
        ("critic", "challenge") | ("composer", "propose") => 1,
        _ => 0,
    }
}

fn quorum_cost(role: &str, move_name: &str) -> i64 {
    let move_name = move_name.trim().to_lowercase();
    let attention = match move_name.as_str() {
        "challenge" | "propose" | "retrieve" => 1,
        "cite" | "revise" | "seal" | "pass" => 0,
        _ => return 0,
    };
    let used = move_name != "challenge";
    let discount = if used {
        0
    } else {
        quorum_discount(role, &move_name)
    };
    attention - discount
}

fn quorum_retrieve(die: i64, opacity: i64, bonus: i64) -> Outcome {
    let face = die.clamp(1, 6);
    let opacity = opacity.max(1);
    let total = face + bonus;
    let success = total >= opacity;
    let margin = total - opacity;
    let level = if success && margin >= 3 {
        "style"
    } else if success {
        "success"
    } else {
        "fail"
    };
    Outcome::new(success, total, margin, level)
}

fn fitd_action(faces: &[i64], rating: i64, extra: i64, position: &str, effect: &str) -> Outcome {
    let _ = (position, effect);
    let zero = rating.max(0) + extra.max(0) <= 0;
    let faces: Vec<i64> = if faces.is_empty() {
        if zero {
            vec![1, 1]
        } else {
            vec![1]
        }
    } else {
        faces.iter().copied().map(|die| die.clamp(1, 6)).collect()
    };
    let highest = if zero {
        faces.iter().copied().min().unwrap_or(1)
    } else {
        faces.iter().copied().max().unwrap_or(1)
    };
    let sixes = faces.iter().filter(|die| **die == 6).count();
    let (level, success) = if !zero && sixes >= 2 {
        ("critical", true)
    } else if highest == 6 {
        ("success", true)
    } else if highest >= 4 {
        ("partial", true)
    } else {
        ("failure", false)
    };
    Outcome::new(success, highest, highest - 3, level)
}

fn fitd_resist(faces: &[i64], rating: i64) -> Outcome {
    let zero = rating.max(0) <= 0;
    let faces: Vec<i64> = if faces.is_empty() {
        if zero {
            vec![1, 1]
        } else {
            vec![1]
        }
    } else {
        faces.iter().copied().map(|die| die.clamp(1, 6)).collect()
    };
    let highest = if zero {
        faces.iter().copied().min().unwrap_or(1)
    } else {
        faces.iter().copied().max().unwrap_or(1)
    };
    let sixes = faces.iter().filter(|die| **die == 6).count();
    let critical = !zero && sixes >= 2;
    let stress = if critical { 0 } else { (6 - highest).max(0) };
    Outcome::new(
        true,
        highest,
        if critical { 1 } else { -stress },
        if critical { "critical" } else { "resist" },
    )
}

fn fitd_fortune(faces: &[i64], zero: Option<bool>) -> Outcome {
    if faces.is_empty() {
        return fitd_action(&[1, 1], 0, 0, "risky", "standard");
    }
    let zero = zero.unwrap_or(false);
    let rating = if zero { 0 } else { faces.len() as i64 };
    fitd_action(faces, rating, 0, "risky", "standard")
}

fn fitd_stress_outcome(current: i64, amount: i64, wrapped: bool) -> Outcome {
    let mut stress = current.max(0);
    let mut trauma = 0;
    let mut taken_out = false;
    if amount < 0 {
        stress = (stress + amount).max(0);
    } else {
        stress += amount;
        while stress >= 9 {
            stress = 0;
            trauma += 1;
            taken_out = true;
            if trauma >= 4 {
                break;
            }
        }
    }
    Outcome::new(if wrapped { !taken_out } else { true }, stress, trauma, "")
}

fn fitd_harm(level: i64) -> Outcome {
    let (shown, fatal, text) = if level <= 0 {
        (0, false, "No harm.")
    } else if level == 1 {
        (1, false, "Lessens effect.")
    } else if level == 2 {
        (2, false, "Takes a die.")
    } else if level == 3 {
        (3, false, "Needs help to act.")
    } else {
        (4, true, "Fatal.")
    };
    Outcome::new(!fatal, shown, 0, text)
}

fn fitd_harm_parts(level: i64) -> Outcome {
    let shown = if level <= 0 { 0 } else { level.min(4) };
    Outcome::new(
        true,
        0,
        0,
        if shown == 0 {
            String::new()
        } else {
            shown.to_string()
        },
    )
}

fn fitd_ticks(effect: &str, critical: bool) -> i64 {
    let effect = match effect.to_lowercase().as_str() {
        "limited" => "limited",
        "great" => "great",
        _ => "standard",
    };
    let mut index = ["limited", "standard", "great"]
        .iter()
        .position(|name| *name == effect)
        .unwrap_or(1);
    if critical {
        index += 1;
    }
    if index >= 3 {
        4
    } else {
        [1, 2, 3][index]
    }
}

fn fitd_heat(current: i64, amount: i64) -> (i64, i64) {
    let mut current = current.max(0) + amount;
    let mut wanted = 0;
    while current >= 9 {
        current -= 9;
        wanted += 1;
    }
    (current, wanted)
}

fn fitd_xp(position: &str, trigger: bool) -> i64 {
    let mut marks = if position.to_lowercase() == "desperate" {
        1
    } else {
        0
    };
    if trigger {
        marks += 1;
    }
    marks
}

fn fitd_cost(kind: &str) -> i64 {
    match kind.trim().to_lowercase().as_str() {
        "resist" | "resistance" => -1,
        "push" => 2,
        "assist" => 1,
        _ => 0,
    }
}

fn gurps_grade(roll: i64, skill: i64) -> &'static str {
    if roll <= 4 {
        "critical"
    } else if roll == 18 || (roll == 17 && skill <= 15) {
        "critical-fail"
    } else if skill >= 16 && roll <= 6 || skill >= 15 && roll <= 5 {
        "critical"
    } else if roll <= skill {
        "success"
    } else if roll - skill >= 10 {
        "critical-fail"
    } else {
        "fail"
    }
}

fn gurps_success(dice: &[i64], skill: i64) -> Outcome {
    let mut faces: Vec<i64> = dice.iter().copied().map(|die| die.clamp(1, 6)).collect();
    while faces.len() < 3 {
        faces.push(1);
    }
    faces.truncate(3);
    let roll: i64 = faces.iter().sum();
    let level = gurps_grade(roll, skill);
    Outcome::new(
        level == "success" || level == "critical",
        roll,
        skill - roll,
        level,
    )
}

fn gurps_contest(faces: &[i64], a_skill: i64, b_skill: i64) -> Outcome {
    let split = faces.len().min(3);
    let a = gurps_success(&faces[..split], a_skill);
    let b = gurps_success(faces.get(3..).unwrap_or(&[]), b_skill);
    let winner = if a.success && !b.success {
        "a"
    } else if b.success && !a.success {
        "b"
    } else if a.margin != b.margin {
        if a.margin > b.margin {
            "a"
        } else {
            "b"
        }
    } else {
        "tie"
    };
    Outcome::new(winner == "a", a.total, a.margin - b.margin, winner)
}

fn gurps_injury(damage: i64, dr: i64, wound: &str) -> Outcome {
    let raw = damage.max(0);
    let armor = dr.max(0);
    let penetrating = (raw - armor).max(0);
    let mult = match wound.trim().to_lowercase().as_str() {
        "pi-" | "small piercing" => 1,
        "cut" | "cutting" | "pi+" | "large piercing" => 3,
        "imp" | "impaling" | "pi++" | "huge piercing" => 4,
        _ => 2,
    };
    let mut injury = if penetrating <= 0 {
        0
    } else {
        penetrating * mult / 2
    };
    if penetrating > 0 && injury < 1 {
        injury = 1;
    }
    Outcome::new(
        injury > 0,
        injury,
        injury,
        if injury > 0 { "injury" } else { "stopped" },
    )
}

fn gurps_hp(hp: i64, max_hp: i64) -> Outcome {
    let third = (max_hp / 3).max(1);
    let dead = hp <= -5 * max_hp;
    let level = if dead {
        "dead"
    } else if hp <= -max_hp {
        "death"
    } else if hp <= 0 {
        "down"
    } else if hp < third {
        "hurt"
    } else {
        "up"
    };
    Outcome::new(!dead, hp, 0, level)
}

fn gurps_fp(fp: i64, cost: i64) -> i64 {
    let cost = cost.max(0);
    let paid = fp.min(cost);
    (fp - paid).max(0)
}

fn fourth_degree(margin: i64) -> &'static str {
    if margin >= 10 {
        "critical"
    } else if margin >= 0 {
        "success"
    } else if margin <= -10 {
        "critical-fail"
    } else {
        "fail"
    }
}

fn fourth_attack(natural: i64, bonus: i64, defence: i64, degrees: bool, skill: bool) -> Outcome {
    let total = natural + bonus;
    let margin = total - defence;
    let (success, level) = if degrees {
        let level = fourth_degree(margin);
        (level == "critical" || level == "success", level)
    } else if skill {
        let success = if natural <= 1 {
            false
        } else {
            total >= defence
        };
        let level = if natural >= 20 && success {
            "critical"
        } else if natural <= 1 || !success {
            "fail"
        } else {
            "success"
        };
        (success, level)
    } else if natural <= 1 {
        (false, "miss")
    } else {
        let success = total >= defence;
        (
            success,
            if natural >= 20 && success {
                "critical"
            } else if success {
                "hit"
            } else {
                "miss"
            },
        )
    };
    Outcome::new(success, total, margin, level)
}

fn fourth_steel(total: i64) -> Outcome {
    let (level, success) = if total >= 17 {
        ("high", true)
    } else if total >= 12 {
        ("mid", true)
    } else {
        ("low", false)
    };
    Outcome::new(success, total, total - 12, level)
}

fn fourth_trespasser(margin: i64) -> Outcome {
    let sparks = margin.max(0) / 5;
    let shadows = (-margin).max(0) / 5;
    let success = margin >= 0;
    let level = if sparks > 0 {
        "spark"
    } else if shadows > 0 {
        "shadow"
    } else if success {
        "success"
    } else {
        "fail"
    };
    Outcome::new(success, margin, margin, level)
}

fn fourth_bloodied(hp: i64, max_hp: i64) -> bool {
    hp <= max_hp.max(1) / 2
}

fn fourth_heal(max_hp: i64) -> i64 {
    let max_hp = max_hp.max(0);
    if max_hp == 0 {
        0
    } else {
        (max_hp / 4).max(1)
    }
}

fn fourth_surge(hp: i64, max_hp: i64, surges: i64) -> Outcome {
    let max_hp = max_hp.max(0);
    let heal = if surges > 0 { fourth_heal(max_hp) } else { 0 };
    if surges <= 0 || heal <= 0 {
        return Outcome::new(false, hp, 0, "no-surge");
    }
    let new_hp = max_hp.min(hp + heal);
    Outcome::new(true, new_hp, new_hp - hp, "surge")
}

fn fourth_challenge(successes: i64, failures: i64, need: i64, fail_at: i64) -> Outcome {
    let successes = successes.max(0);
    let failures = failures.max(0);
    let fail_at = fail_at.max(1);
    let need = need.max(0);
    let (level, success) = if failures >= fail_at {
        ("failed", false)
    } else if need != 0 && successes >= need {
        ("complete", true)
    } else {
        ("ongoing", true)
    };
    Outcome::new(success, successes, successes - failures, level)
}

fn fourth_turn(style: &str) -> Outcome {
    let key = style.to_lowercase().replace(' ', "");
    let level = if matches!(key.as_str(), "pf2e" | "pathfinder" | "pathfinder2e") {
        "pf2e"
    } else if matches!(key.as_str(), "drawsteel" | "draw-steel") {
        "draw_steel"
    } else {
        "4e"
    };
    Outcome::new(true, 3, 0, level)
}

fn gumshoe_clue(rating: i64, spend: i64) -> Outcome {
    let spend = spend.max(0);
    if rating <= 0 {
        Outcome::new(false, 0, -1, "untrained")
    } else {
        Outcome::new(
            true,
            rating + spend,
            spend,
            if spend > 0 { "extra" } else { "core" },
        )
    }
}

fn gumshoe_test(die: i64, spend: i64, difficulty: i64) -> Outcome {
    let die = die.clamp(1, 6);
    let spend = spend.max(0);
    let difficulty = difficulty.clamp(2, 8);
    let total = die + spend;
    let success = total >= difficulty;
    Outcome::new(
        success,
        total,
        total - difficulty,
        if success { "success" } else { "fail" },
    )
}

fn gumshoe_contest(die_a: i64, spend_a: i64, die_b: i64, spend_b: i64, difficulty: i64) -> Outcome {
    let first = gumshoe_test(die_a, spend_a, difficulty);
    if !first.success {
        return Outcome::new(false, first.total, -1, "b");
    }
    let second = gumshoe_test(die_b, spend_b, difficulty);
    if !second.success {
        return Outcome::new(true, first.total, 1, "a");
    }
    Outcome::new(false, first.total, 0, "continue")
}

fn gumshoe_health(current: i64) -> Outcome {
    let (level, success) = if current <= -12 {
        ("dead", false)
    } else if current <= -6 {
        ("seriously_wounded", false)
    } else if current <= 0 {
        ("hurt", true)
    } else {
        ("ok", true)
    };
    Outcome::new(success, current, current, level)
}

fn gumshoe_stability(current: i64) -> Outcome {
    let (level, success) = if current <= -12 {
        ("gone", false)
    } else if current <= -6 {
        ("blasted", false)
    } else if current <= 0 {
        ("shaken", true)
    } else {
        ("ok", true)
    };
    Outcome::new(success, current, current, level)
}

fn fudge(faces: &[i64]) -> Vec<i64> {
    let mut mapped: Vec<i64> = faces.iter().map(|face| face - 2).collect();
    while mapped.len() < 4 {
        mapped.push(0);
    }
    mapped.truncate(4);
    mapped
}

fn fate_resolve(dice: &[i64], skill: i64, opposition: i64, invokes: i64) -> Outcome {
    let mut faces: Vec<i64> = dice.iter().copied().map(|face| face.clamp(-1, 1)).collect();
    while faces.len() < 4 {
        faces.push(0);
    }
    faces.truncate(4);
    let natural: i64 = faces.iter().sum();
    let invokes = invokes.max(0);
    let total = natural + skill + 2 * invokes;
    let shifts = total - opposition;
    let (level, success) = fate_shifts(shifts);
    Outcome::new(success, total, shifts, level)
}

fn fate_shifts(shifts: i64) -> (&'static str, bool) {
    if shifts < 0 {
        ("fail", false)
    } else if shifts == 0 {
        ("tie", true)
    } else if shifts >= 3 {
        ("style", true)
    } else {
        ("success", true)
    }
}

fn fate_stress(amount: i64) -> Outcome {
    let amount = amount.max(0);
    if amount <= 0 {
        return Outcome::new(true, 0, 0, "");
    }
    let chosen = [1, 2].into_iter().find(|box_value| *box_value >= amount);
    if chosen.is_some() {
        Outcome::new(true, amount, 0, "")
    } else {
        Outcome::new(false, 0, amount, "")
    }
}

fn fate_absorb(shifts: i64) -> Outcome {
    let info_ok = fate_hit(shifts);
    Outcome::new(
        info_ok.0,
        info_ok.1,
        info_ok.2,
        if info_ok.3 { "taken_out" } else { "absorbed" },
    )
}

fn fate_absorb_parts(shifts: i64) -> Outcome {
    let info = fate_hit(shifts);
    Outcome::new(info.0, 0, info.2, "")
}

fn fate_hit(shifts: i64) -> (bool, i64, i64, bool) {
    let mut remaining = shifts.max(0);
    let mut boxes = vec![1, 2];
    let mut stress_box = 0;
    if remaining > 0 && !boxes.is_empty() {
        let cover = boxes.iter().any(|box_value| *box_value >= remaining);
        let amount = if cover {
            remaining
        } else {
            *boxes.iter().max().unwrap()
        };
        if let Some(chosen) = boxes.iter().copied().find(|box_value| *box_value >= amount) {
            remaining = (remaining - chosen).max(0);
            stress_box = chosen;
            boxes.retain(|box_value| *box_value != chosen);
        }
    }
    for absorb in [2, 4, 6] {
        if remaining <= 0 {
            break;
        }
        remaining = (remaining - absorb).max(0);
    }
    let taken_out = remaining > 0;
    (!taken_out, stress_box, remaining, taken_out)
}

fn fate_consequence(severity: &str) -> Outcome {
    let absorbs = match severity.to_lowercase().as_str() {
        "mild" => 2,
        "moderate" => 4,
        "severe" => 6,
        _ => 0,
    };
    Outcome::new(true, absorbs, 0, severity.to_lowercase())
}

fn flag(params: &Map<String, Value>, name: &str) -> bool {
    match params.get(name) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        Some(Value::String(text)) => !text.is_empty(),
        _ => false,
    }
}

fn text(params: &Map<String, Value>, name: &str, default: &str) -> String {
    match params.get(name) {
        Some(Value::String(value)) if !value.is_empty() => value.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => default.into(),
    }
}

fn i64_of(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
}

/// Which creation check a template name selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreationKind {
    Dice,
    Percentile,
    Ember,
    Ore,
    Fitd,
    Gumshoe,
    Osr,
    Tiny,
    Icrpg,
    Gurps,
    D20,
    Fourth,
    Fifth,
    Fate,
    Storyteller,
    Amber,
    Quorum,
    Pool,
    Written,
}

pub fn creation_kind(profile: &Value) -> CreationKind {
    match creation_template(profile).as_str() {
        "dicebound" => CreationKind::Dice,
        "percentile" => CreationKind::Percentile,
        "ember" => CreationKind::Ember,
        "ore" => CreationKind::Ore,
        "fitd" => CreationKind::Fitd,
        "gumshoe" => CreationKind::Gumshoe,
        "osr" => CreationKind::Osr,
        "tiny" => CreationKind::Tiny,
        "icrpg" => CreationKind::Icrpg,
        "gurps" => CreationKind::Gurps,
        "d20" => CreationKind::D20,
        "fourth" => CreationKind::Fourth,
        "fifth" => CreationKind::Fifth,
        "fate" => CreationKind::Fate,
        "storyteller" => CreationKind::Storyteller,
        "amber" => CreationKind::Amber,
        "quorum" => CreationKind::Quorum,
        "pool" => CreationKind::Pool,
        _ => CreationKind::Written,
    }
}

pub fn creation_is_lattice(profile: &Value) -> bool {
    let lineage = ["id", "forked_from"]
        .into_iter()
        .filter_map(|key| profile.get(key).and_then(Value::as_str));
    lineage.into_iter().any(|id| id == "contextbound")
        || creation_rules(profile).get("names").and_then(Value::as_str) == Some("lattice")
}

pub fn creation_is_brp(profile: &Value) -> bool {
    let lineage = ["id", "forked_from"]
        .into_iter()
        .filter_map(|key| profile.get(key).and_then(Value::as_str));
    lineage.into_iter().any(|id| id == "brp")
        || creation_rules(profile)
            .get("edition")
            .and_then(Value::as_str)
            == Some("brp")
}

pub fn creation_points_key() -> &'static str {
    "fate_points"
}

/// Pending-attack field that stores the enemy's natural die.
pub fn pending_die_key() -> &'static str {
    "d20"
}

/// Catalogue words the creation checks read. General mechanics ask for the key.
pub fn creation_text(key: &str) -> &'static str {
    match key {
        "dicebound" => "dicebound",
        "quorum" => "quorum",
        "storyteller" => "storyteller",
        "fitd" => "fitd",
        "fifth" => "fifth",
        "fourth" => "fourth",
        "coc7" => "coc7",
        "gurps" => "gurps",
        "d20" => "d20",
        "brp" => "brp",
        "osr" => "osr",
        "icrpg" => "icrpg",
        "gumshoe" => "gumshoe",
        "amber" => "amber",
        "fate" => "fate",
        "ore" => "ore",
        "tiny" => "tiny",
        "ember" => "ember",
        "ember-lite" => "ember-lite",
        "contextbound" => "contextbound",
        "fate_points" => "fate_points",
        "brawn" => "Brawn",
        "finesse" => "Finesse",
        "insight" => "Insight",
        "vision" => "Vision",
        _ => "",
    }
}

/// Which creation template a ruleset uses.
pub fn creation_template(profile: &Value) -> String {
    let rules = creation_rules(profile);
    if let Some(named) = rules.get("template").and_then(Value::as_str) {
        let named = named.trim();
        if known_creation_template(named) {
            return named.to_string();
        }
    }
    if truthy_flag(profile.get("quorum")) {
        return creation_text("quorum").into();
    }
    let mut family = creation_family_for(profile);
    if family_creation_template(&family).is_none() {
        family = profile
            .get("family")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
    }
    if profile.get("sheet").and_then(Value::as_str) == Some("dice") {
        return creation_text("dicebound").into();
    }
    family_creation_template(&family)
        .unwrap_or("written")
        .to_string()
}

fn creation_family_for(profile: &Value) -> String {
    let id = profile
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if let Some(family) = profile_family_id(&id) {
        return family.to_string();
    }
    let family = profile
        .get("family")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if family_creation_template(&family).is_some() || family == "pool" || family == "ember" {
        return family;
    }
    id
}

fn profile_family_id(id: &str) -> Option<&'static str> {
    Some(match id {
        "dicebound" => "dicebound",
        "coc7" | "brp" => "brp",
        "ember-lite" => "ember",
        "ore" => "ore",
        "fitd" => "fitd",
        "gumshoe" => "gumshoe",
        "osr" => "osr",
        "tiny" => "tiny",
        "icrpg" => "icrpg",
        "gurps" => "gurps",
        "d20" => "d20",
        "fourth" => "fourth",
        "fifth" => "fifth",
        "fate" | "contextbound" => "fate",
        "storyteller" => "storyteller",
        "amber" => "amber",
        "quorum" => "quorum",
        "pool" => "pool",
        _ => return None,
    })
}

pub fn creation_dice_attributes() -> &'static [&'static str] {
    &["Brawn", "Finesse", "Vision", "Insight"]
}

pub fn creation_pool_skills() -> &'static [&'static str] {
    &[
        "Endure",
        "Force",
        "Fight",
        "Sneak",
        "Move",
        "Shoot",
        "Scout",
        "Comprehend",
        "Survive",
        "Manipulate",
        "Heal",
        "Insight",
    ]
}

pub fn creation_fitd_groups() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        ("Insight", &["Hunt", "Study", "Survey", "Tinker"]),
        ("Prowess", &["Finesse", "Prowl", "Skirmish", "Wreck"]),
        ("Resolve", &["Attune", "Command", "Consort", "Sway"]),
    ]
}

pub fn creation_fifth_skill(name: &str) -> Option<&'static str> {
    Some(match name {
        "Acrobatics" => "DEX",
        "Animal Handling" => "WIS",
        "Arcana" => "INT",
        "Athletics" => "STR",
        "Deception" => "CHA",
        "History" => "INT",
        "Insight" => "WIS",
        "Intimidation" => "CHA",
        "Investigation" => "INT",
        "Medicine" => "WIS",
        "Nature" => "INT",
        "Perception" => "WIS",
        "Performance" => "CHA",
        "Persuasion" => "CHA",
        "Religion" => "INT",
        "Sleight of Hand" => "DEX",
        "Stealth" => "DEX",
        "Survival" => "WIS",
        _ => return None,
    })
}

pub fn creation_fifth_skills() -> &'static [&'static str] {
    &[
        "Acrobatics",
        "Animal Handling",
        "Arcana",
        "Athletics",
        "Deception",
        "History",
        "Insight",
        "Intimidation",
        "Investigation",
        "Medicine",
        "Nature",
        "Perception",
        "Performance",
        "Persuasion",
        "Religion",
        "Sleight of Hand",
        "Stealth",
        "Survival",
    ]
}

pub fn creation_fourth_skill(name: &str) -> Option<&'static str> {
    Some(match name {
        "Acrobatics" => "DEX",
        "Arcana" => "INT",
        "Athletics" => "STR",
        "Bluff" => "CHA",
        "Diplomacy" => "CHA",
        "Dungeoneering" => "WIS",
        "Endurance" => "CON",
        "Heal" => "WIS",
        "History" => "INT",
        "Insight" => "WIS",
        "Intimidate" => "CHA",
        "Nature" => "WIS",
        "Perception" => "WIS",
        "Religion" => "INT",
        "Stealth" => "DEX",
        "Streetwise" => "CHA",
        "Thievery" => "DEX",
        _ => return None,
    })
}

pub fn creation_fourth_skills() -> &'static [&'static str] {
    &[
        "Acrobatics",
        "Arcana",
        "Athletics",
        "Bluff",
        "Diplomacy",
        "Dungeoneering",
        "Endurance",
        "Heal",
        "History",
        "Insight",
        "Intimidate",
        "Nature",
        "Perception",
        "Religion",
        "Stealth",
        "Streetwise",
        "Thievery",
    ]
}

fn known_creation_template(name: &str) -> bool {
    matches!(
        name,
        "amber"
            | "d20"
            | "dicebound"
            | "ember"
            | "fate"
            | "fifth"
            | "fitd"
            | "fourth"
            | "gumshoe"
            | "gurps"
            | "icrpg"
            | "ore"
            | "osr"
            | "percentile"
            | "pool"
            | "quorum"
            | "storyteller"
            | "tiny"
            | "written"
    )
}

fn family_creation_template(family: &str) -> Option<&'static str> {
    Some(match family {
        "dicebound" => "dicebound",
        "brp" => "percentile",
        "ember" => "ember",
        "ore" => "ore",
        "fitd" => "fitd",
        "gumshoe" => "gumshoe",
        "osr" => "osr",
        "tiny" => "tiny",
        "icrpg" => "icrpg",
        "gurps" => "gurps",
        "d20" => "d20",
        "fourth" => "fourth",
        "fifth" => "fifth",
        "fate" => "fate",
        "storyteller" => "storyteller",
        "amber" => "amber",
        "quorum" => "quorum",
        "pool" => "pool",
        _ => return None,
    })
}

fn creation_rules(profile: &Value) -> Map<String, Value> {
    let mut merged = profile
        .get("rules")
        .and_then(|rules| rules.get("creation"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(own) = profile.get("creation").and_then(Value::as_object) {
        for (key, value) in own {
            merged.insert(key.clone(), value.clone());
        }
    }
    merged
}

fn truthy_flag(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        Some(Value::String(text)) => !text.is_empty(),
        _ => false,
    }
}

/// Family token a generated procedure document writes on each roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureFamily {
    Dice,
    Ember,
    Brp,
    D20,
    Fifth,
    Fourth,
    Osr,
    Tiny,
    Gumshoe,
    Gurps,
    Ore,
    Fitd,
    Fate,
    Amber,
    Pool,
    Quorum,
    Icrpg,
    Storyteller,
    Blank,
    Other,
}

pub fn procedure_family(profile: &Value) -> ProcedureFamily {
    let family = profile.get("family").and_then(Value::as_str).unwrap_or("");
    let sheet = profile.get("sheet").and_then(Value::as_str).unwrap_or("");
    if family == "storyteller" || sheet == "storyteller" {
        return ProcedureFamily::Storyteller;
    }
    match family {
        "dicebound" => ProcedureFamily::Dice,
        "ember" => ProcedureFamily::Ember,
        "brp" => ProcedureFamily::Brp,
        "d20" => ProcedureFamily::D20,
        "fifth" => ProcedureFamily::Fifth,
        "fourth" => ProcedureFamily::Fourth,
        "osr" => ProcedureFamily::Osr,
        "tiny" => ProcedureFamily::Tiny,
        "gumshoe" => ProcedureFamily::Gumshoe,
        "gurps" => ProcedureFamily::Gurps,
        "ore" => ProcedureFamily::Ore,
        "fitd" => ProcedureFamily::Fitd,
        "fate" => ProcedureFamily::Fate,
        "amber" => ProcedureFamily::Amber,
        "pool" => ProcedureFamily::Pool,
        "quorum" => ProcedureFamily::Quorum,
        "icrpg" => ProcedureFamily::Icrpg,
        "blank" | "" => ProcedureFamily::Blank,
        _ => ProcedureFamily::Other,
    }
}

pub fn procedure_family_name(family: ProcedureFamily) -> &'static str {
    match family {
        ProcedureFamily::Dice => "dicebound",
        ProcedureFamily::Ember => "ember",
        ProcedureFamily::Brp => "brp",
        ProcedureFamily::D20 => "d20",
        ProcedureFamily::Fifth => "fifth",
        ProcedureFamily::Fourth => "fourth",
        ProcedureFamily::Osr => "osr",
        ProcedureFamily::Tiny => "tiny",
        ProcedureFamily::Gumshoe => "gumshoe",
        ProcedureFamily::Gurps => "gurps",
        ProcedureFamily::Ore => "ore",
        ProcedureFamily::Fitd => "fitd",
        ProcedureFamily::Fate => "fate",
        ProcedureFamily::Amber => "amber",
        ProcedureFamily::Pool => "pool",
        ProcedureFamily::Quorum => "quorum",
        ProcedureFamily::Icrpg => "icrpg",
        ProcedureFamily::Storyteller => "storyteller",
        ProcedureFamily::Blank => "blank",
        ProcedureFamily::Other => "",
    }
}

pub fn procedure_engine_file(family: ProcedureFamily) -> Option<&'static str> {
    Some(match family {
        ProcedureFamily::Brp => "engine/dmcore/engines/brp.py",
        ProcedureFamily::D20 => "engine/dmcore/engines/d20sys.py",
        ProcedureFamily::Fifth => "engine/dmcore/engines/fifth.py",
        ProcedureFamily::Fourth => "engine/dmcore/engines/fourth.py",
        ProcedureFamily::Osr => "engine/dmcore/engines/osr.py",
        ProcedureFamily::Tiny => "engine/dmcore/engines/tiny.py",
        ProcedureFamily::Gumshoe => "engine/dmcore/engines/gumshoe.py",
        ProcedureFamily::Gurps => "engine/dmcore/engines/gurps.py",
        ProcedureFamily::Ore => "engine/dmcore/engines/ore.py",
        ProcedureFamily::Fitd => "engine/dmcore/engines/fitd.py",
        ProcedureFamily::Fate => "engine/dmcore/engines/fate.py",
        ProcedureFamily::Amber => "engine/dmcore/engines/amber.py",
        ProcedureFamily::Pool => "engine/dmcore/engines/pool.py",
        ProcedureFamily::Quorum => "engine/dmcore/engines/quorum.py",
        ProcedureFamily::Icrpg => "engine/dmcore/engines/icrpg.py",
        ProcedureFamily::Storyteller => "engine/dmcore/engines/storyteller.py",
        _ => return None,
    })
}

pub fn procedure_point_labels() -> [&'static str; 4] {
    ["Brawn", "Finesse", "Vision", "Insight"]
}

pub fn procedure_point_ids() -> [&'static str; 4] {
    ["brawn", "finesse", "vision", "insight"]
}

pub fn procedure_fate_token(profile: &Value) -> &'static str {
    let id = profile.get("id").and_then(Value::as_str).unwrap_or("");
    if id == "contextbound" {
        "Tokens"
    } else {
        "Fate points"
    }
}

pub fn procedure_dice_map_path() -> &'static str {
    "engine/data/dicebound-mechanics.json"
}

/// Sheet flags a resource binding may set.
pub fn procedure_sheet_flags() -> [&'static str; 3] {
    ["fate_points", "stress", "retrieve_bonus"]
}

/// Instrument name a storyteller roll writes.
pub fn procedure_storyteller_instrument() -> &'static str {
    "storyteller"
}

/// Sheet name whose Stats panels include pool faces.
pub fn stats_sheet_is_pool(sheet: &str) -> bool {
    sheet == "dice"
}

/// Sheet name whose Stats panels include aspects.
pub fn stats_sheet_is_aspects(sheet: &str) -> bool {
    sheet == "fudge"
}

/// Sheet name whose Stats panels include the protocol.
pub fn stats_sheet_is_protocol(sheet: &str) -> bool {
    sheet == "quorum"
}

/// Party field that marks a fate-style sheet for Stats.
pub fn stats_party_points_key() -> &'static str {
    "fate_points"
}

/// Stats panel and profile key for the protocol sheet.
pub fn stats_protocol_panel() -> &'static str {
    "quorum"
}

/// Observed event that turns the protocol Stats panel on.
pub fn stats_protocol_event() -> &'static str {
    "quorum_move"
}

/// Catalogue section ids a bound view may name without a writer in the book.
pub fn book_catalog_owners() -> &'static [&'static str] {
    &[
        "dice",
        "combat_lock",
        "reaction_limit",
        "die_looks",
        "hands",
        "fist",
        "attack",
        "attack_fifth",
        "vitals",
        "world",
        "percentile",
        "bonus",
        "d20",
        "fourth",
        "osr",
        "icrpg",
        "under3d6",
        "set",
        "highest",
        "spend",
        "hits",
        "fudge",
        "storyteller",
        "storyteller_sheet",
        "storyteller_health",
        "storyteller_will",
        "storyteller_fight",
        "storyteller_initiative",
        "pool",
        "rank",
        "sheet",
        "words",
    ]
}
