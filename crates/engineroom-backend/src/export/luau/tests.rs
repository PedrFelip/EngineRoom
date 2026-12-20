//! Tests for the Luau export sandbox, validation and canonical serialization.

use super::{annotations, input, pgn, runner, script_of};
use crate::{
    export::{Annotations, ExportError, ExportPolicy, LuauPolicy, render},
    review::{
        core,
        types::{Classification, FocusSide, PackedMove, RawPosition, ReviewResult},
    },
};
use shakmaty::{Chess, Position};

const DEMO_PGN: &str = "[Event \"Estudo de abertura\"]\n[White \"Jogador de brancas\"]\n[Black \"Jogador de pretas\"]\n[Result \"*\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O *";

/// Up to four legal half-moves from `board`, always taking the first legal
/// move, so every fixture PV is a real line.
fn line(board: &Chess) -> Vec<PackedMove> {
    let mut position = board.clone();
    let mut pv = Vec::new();
    for _ in 0..4 {
        let Some(m) = position.legal_moves().first().cloned() else {
            break;
        };
        pv.push(PackedMove::played(m, false));
        position.play_unchecked(m);
    }
    pv
}

fn review_from(pgn_text: &str) -> ReviewResult {
    let game = core::extract(pgn_text).expect("legal test PGN");
    let raw = game
        .positions
        .iter()
        .enumerate()
        .map(|(ply, board)| RawPosition {
            fen: game.fens[ply].clone(),
            cp: 0,
            depth: 12,
            pv: line(board),
            lines: Vec::new(),
        })
        .collect::<Vec<_>>();
    core::build(&game, &raw).expect("complete raw review")
}

/// Demo game with 6. Re1 (ply 11) a blunder and 6... b5 (ply 12) a mistake.
fn fixture() -> (pgn::Source, ReviewResult) {
    let mut result = review_from(DEMO_PGN);
    for m in &mut result.moves {
        m.classification = Classification::Bom;
    }
    result.moves[10].classification = Classification::Blunder;
    result.moves[11].classification = Classification::Erro;
    (pgn::parse_source(DEMO_PGN, "*"), result)
}

fn run(script: &str, disclose: bool) -> Result<String, ExportError> {
    let (source, result) = fixture();
    let annotations = runner::run(script, "teste", result.moves.len(), |lua| {
        input::build(
            lua,
            &source,
            &result,
            input::InputOptions {
                disclose_engine_lines: disclose,
                focus_side: FocusSide::White,
            },
        )
    })?;
    pgn::serialize(&source, &result, &annotations)
}

fn policy(luau: LuauPolicy) -> ExportPolicy {
    ExportPolicy {
        annotations: Annotations::Luau(luau),
        focus_side: FocusSide::White,
    }
}

#[test]
fn coach_flags_blunders_and_limits_the_variation_to_four_plies() {
    let output = run(runner::COACH, true).expect("coach script should run");
    assert!(
        output.contains("6. Re1 $4"),
        "blunder carries the NAG: {output}"
    );
    assert!(
        output.contains("Blunder: melhor linha"),
        "coach comments the best line: {output}"
    );
    let after = &output[output.find("$4").expect("NAG present")..];
    let variation = after.split_once('(').unwrap().1.split_once(')').unwrap().0;
    let plies = variation
        .split_whitespace()
        .filter(|token| !token.ends_with('.'))
        .count();
    assert!(plies <= 4, "variation has {plies} plies: {variation}");
}

#[test]
fn worksheet_places_the_exact_prompt_before_the_challenged_move_without_engine_lines() {
    let output = run(runner::WORKSHEET, false).expect("worksheet script should run");
    const PROMPT: &str = "Exercício: qual é o melhor lance? (não consulte a linha do motor)";
    assert!(
        output.contains(&format!("{{{PROMPT}}} 6. Re1")),
        "prompt must immediately precede the challenged move: {output}"
    );
    assert!(!output.contains('$'), "worksheet must not flag with NAGs");
    assert_eq!(
        output.matches('(').count(),
        output.matches(PROMPT).count(),
        "worksheet must not add engine variations: {output}"
    );
}

#[test]
fn engine_line_disclosure_is_owned_by_the_policy() {
    assert!(script_of(&LuauPolicy::Coach).1);
    assert!(
        !script_of(&LuauPolicy::Worksheet).1,
        "worksheet never sees lines"
    );
    let custom = |engine_lines| LuauPolicy::Custom {
        source: String::new(),
        engine_lines,
    };
    assert!(!script_of(&custom(false)).1);
    assert!(script_of(&custom(true)).1);
}

#[test]
fn restricted_input_withholds_all_engine_candidate_data() {
    let script = r#"
        local m = input.moves[11]
        return { annotations = { {
            ply = 1,
            commentAfter = tostring(m.topLine) .. "/" .. tostring(input.moves[1].topLine)
        } } }
    "#;
    let output = run(script, false).expect("restricted script should run");
    assert!(output.contains("{nil/nil}"), "no PV table leaked: {output}");
    let disclosed = run(script, true).expect("disclosed script should run");
    assert!(!disclosed.contains("{nil/nil}"), "Coach data: {disclosed}");
}

#[test]
fn custom_script_controls_policy_and_reads_the_focus_side() {
    let script = r#"
        return { annotations = { {
            ply = 2,
            nag = "?",
            commentAfter = "Revise " .. input.options.focusSide
        } } }
    "#;
    let output = run(script, false).expect("custom script should run");
    assert!(output.contains("e5 $2 {Revise w}"), "custom note: {output}");
}

#[test]
fn validation_rejects_out_of_range_plies_unknown_nags_and_duplicates() {
    let cases = [
        ("return { annotations = { { ply = 999 } } }", "ply"),
        (
            "return { annotations = { { ply = 1, nag = 'xyz' } } }",
            "NAG",
        ),
        (
            "return { annotations = { { ply = 1 }, { ply = 1 } } }",
            "mais de uma vez",
        ),
    ];
    for (script, expected) in cases {
        match run(script, false) {
            Err(ExportError::Validation(message)) => {
                assert!(message.contains(expected), "expected {expected}: {message}");
            }
            other => panic!("expected validation error for {script:?}, got {other:?}"),
        }
    }
    assert!(run("return { annotations = {} , bad = 1 }", false).is_ok());
}

#[test]
fn validation_enforces_comment_and_variation_bounds() {
    let long_comment = format!(
        "return {{ annotations = {{ {{ ply = 1, commentAfter = string.rep('x', {}) }} }} }}",
        annotations::MAX_COMMENT_CHARS + 1
    );
    assert!(matches!(
        run(&long_comment, false),
        Err(ExportError::Limit(_))
    ));
    let long_variation = r#"
        return { annotations = { {
            ply = 1,
            variation = { 'e2e4','e7e5','g1f3','b8c6','f1b5','a7a6' }
        } } }
    "#;
    assert!(matches!(
        run(long_variation, false),
        Err(ExportError::Limit(_))
    ));
}

#[test]
fn illegal_pv_moves_stop_the_line_and_never_reach_the_pgn() {
    let (source, mut result) = fixture();
    let legal = result.positions[10].pv[0];
    let illegal: PackedMove = "a1a8".parse().expect("well-formed UCI");
    result.positions[10].pv = vec![legal, illegal, illegal];
    let script = r#"
        return { annotations = { {
            ply = 11,
            commentAfter = tostring(#input.moves[11].topLine)
        } } }
    "#;
    let annotations = runner::run(script, "teste", result.moves.len(), |lua| {
        input::build(
            lua,
            &source,
            &result,
            input::InputOptions {
                disclose_engine_lines: true,
                focus_side: FocusSide::White,
            },
        )
    })
    .expect("script runs");
    let output = pgn::serialize(&source, &result, &annotations).expect("legal PGN");
    assert!(
        output.contains("{1}"),
        "PV truncated at illegal move: {output}"
    );
}

#[test]
fn variation_san_is_regenerated_from_uci_and_illegal_lines_are_dropped() {
    let script = r#"
        return { annotations = {
            { ply = 1, variation = { 'd2d4', 'a1a1', 'e7e5' } },
            { ply = 2, variation = { 'a1a1' } },
            { ply = 3, variation = { 'f1c4', 'f8c5' } }
        } }
    "#;
    let output = run(script, false).expect("script runs");
    assert!(
        output.contains("(1. d4)"),
        "stops at first illegal: {output}"
    );
    assert!(output.contains("(2. Bc4 Bc5)"), "SAN from Rust: {output}");
    assert!(
        !output.contains("a1a1"),
        "illegal UCI never written: {output}"
    );
    assert!(!output.contains("()"), "empty line omitted: {output}");
}

#[test]
fn sandbox_stops_runaway_scripts_and_blocks_host_apis_and_randomness() {
    assert!(matches!(
        run("while true do end", false),
        Err(ExportError::Limit(_))
    ));
    let bomb = "local t = {} for i = 1, 200000 do t[i] = string.rep('x', 64) end return { annotations = {} }";
    assert!(
        matches!(run(bomb, false), Err(ExportError::Limit(_))),
        "allocation must hit the memory cap"
    );
    assert!(run("return { annotations = {", false).is_err());
    assert!(matches!(
        run("return 42", false),
        Err(ExportError::Validation(_))
    ));
    let blocked = run(
        r#"
            return { annotations = { {
                ply = 1,
                commentAfter = tostring(os) .. '/' .. tostring(io) .. '/' .. tostring(require)
                    .. '/' .. tostring(math.random) .. '/' .. tostring(math.floor(2.5))
            } } }
        "#,
        false,
    )
    .expect("script runs");
    assert!(
        blocked.contains("{nil/nil/nil/nil/2}"),
        "no host I/O or randomness, math still works: {blocked}"
    );
}

#[test]
fn wall_budget_starts_when_the_script_runs_not_during_input_construction() {
    let (source, result) = fixture();
    let outcome = runner::run(
        "return { annotations = {} }",
        "teste",
        result.moves.len(),
        |lua| {
            // Longer than the 80 ms deadline: only evaluation is charged.
            std::thread::sleep(std::time::Duration::from_millis(150));
            input::build(
                lua,
                &source,
                &result,
                input::InputOptions {
                    disclose_engine_lines: true,
                    focus_side: FocusSide::White,
                },
            )
        },
    );
    assert!(
        outcome.is_ok(),
        "slow input is not script time: {outcome:?}"
    );
}

#[test]
fn preserves_tags_fen_result_and_black_to_move_numbering() {
    let pgn_text =
        "[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/4K3/7k b - - 0 1\"]\n[Result \"1-0\"]\n\n1... Kh2 *";
    let source = pgn::parse_source(pgn_text, "1-0");
    let result = review_from(pgn_text);
    let output = pgn::serialize(&source, &result, &[]).expect("legal FEN game");
    assert!(
        output.contains("[SetUp \"1\"]"),
        "SetUp preserved: {output}"
    );
    assert!(output.contains("[FEN \"8/8/8/8/8/8/4K3/7k b - - 0 1\"]"));
    assert!(output.contains("[Result \"1-0\"]"), "Result: {output}");
    assert!(output.contains("1... Kh2 1-0"), "black numbering: {output}");
}

#[test]
fn preview_and_export_render_identical_legal_pgn_for_every_policy() {
    let (_, result) = fixture();
    let custom = LuauPolicy::Custom {
        source: "return { annotations = { { ply = 11, nag = '?!', commentBefore = 'Pense.' } } }"
            .into(),
        engine_lines: false,
    };
    for luau in [LuauPolicy::Coach, LuauPolicy::Worksheet, custom] {
        let preview = super::produce(DEMO_PGN, &result, FocusSide::White, &luau).expect("preview");
        let exported = render(DEMO_PGN, &result, &policy(luau)).expect("export");
        assert_eq!(preview.pgn, exported, "preview and file agree");
        let reparsed = core::extract(&exported).expect("exported PGN is legal");
        assert_eq!(reparsed.fens, core::extract(DEMO_PGN).unwrap().fens);
        assert_eq!(preview.plies.len(), result.moves.len());
        assert!(preview.plies[10].has_annotation());
    }
}

#[test]
fn preview_rows_carry_positions_and_worksheet_rows_hide_lines() {
    let (_, result) = fixture();
    let coach = super::produce(DEMO_PGN, &result, FocusSide::White, &LuauPolicy::Coach).unwrap();
    let row = &coach.plies[10];
    assert_eq!(row.played_san, "Re1");
    assert_eq!(row.nag.map(super::Nag::glyph), Some("??"));
    assert!(!row.variation.is_empty());
    assert_eq!(row.variation[0].before, row.before);
    assert_eq!(row.before.turn(), shakmaty::Color::White);

    let worksheet =
        super::produce(DEMO_PGN, &result, FocusSide::White, &LuauPolicy::Worksheet).unwrap();
    assert!(worksheet.plies.iter().all(|row| row.variation.is_empty()));
    assert!(worksheet.plies[10].comment_before.is_some());
}

#[test]
fn luau_export_rejects_a_review_of_another_game() {
    let (_, result) = fixture();
    assert_eq!(
        render("1. d4 d5 *", &result, &policy(LuauPolicy::Coach)),
        Err(ExportError::ReviewMismatch)
    );
}

#[test]
fn error_messages_are_actionable() {
    assert_eq!(
        ExportError::Validation("ply inválido".into()).to_string(),
        "Anotações inválidas: ply inválido"
    );
    assert_eq!(
        ExportError::Limit("muito longo".into()).to_string(),
        "Limite excedido: muito longo"
    );
}

#[test]
fn script_files_are_bounded_luau_text() {
    let directory = tempfile::tempdir().unwrap();
    let script = directory.path().join("policy.luau");
    std::fs::write(&script, "return { annotations = {} }").unwrap();
    assert_eq!(
        super::read_script(&script).unwrap(),
        "return { annotations = {} }"
    );
    let empty = directory.path().join("empty.luau");
    std::fs::write(&empty, "  \n").unwrap();
    assert!(matches!(
        super::read_script(&empty),
        Err(ExportError::Validation(_))
    ));
    let wrong = directory.path().join("policy.lua");
    std::fs::write(&wrong, "return {}").unwrap();
    assert!(matches!(
        super::read_script(&wrong),
        Err(ExportError::Validation(_))
    ));
    let large = directory.path().join("large.luau");
    std::fs::write(&large, "-".repeat(super::MAX_SCRIPT_BYTES + 1)).unwrap();
    assert!(matches!(
        super::read_script(&large),
        Err(ExportError::Limit(_))
    ));
    assert!(matches!(
        super::read_script(&directory.path().join("missing.luau")),
        Err(ExportError::Io { .. })
    ));
}

#[test]
fn preserves_separated_tags_and_normalizes_result_like_standard() {
    for source in [
        "[Event \"X\"]\n\n[White \"Y\"]\n[Result \"*\"]\n\n1. e4 e5 *",
        "[Result \"1-0\"]\n[Result \"0-1\"]\n\n1. e4 e5 1-0",
        "1. e4 e5 1-0",
    ] {
        let result = review_from(source);
        let output = render(source, &result, &policy(LuauPolicy::Coach)).unwrap();
        let standard = crate::export::annotated_pgn(source, &result).unwrap();
        let expected = standard.split_whitespace().last().unwrap();
        assert_eq!(output.matches("[Result ").count(), 1);
        assert!(output.contains(&format!("[Result \"{expected}\"]")));
        assert!(output.trim_end().ends_with(expected));
        if source.contains("[White ") {
            assert!(output.contains("[White \"Y\"]"));
        }
    }
}

#[test]
fn rejects_sparse_annotations_and_variations() {
    for script in [
        "return {annotations = {[2] = {ply=1, commentAfter='hi'}}}",
        "return {annotations = {{ply=1, variation = {[2]='e2e4'}}}}",
    ] {
        assert!(matches!(
            run(script, false),
            Err(ExportError::Validation(_))
        ));
    }
}
