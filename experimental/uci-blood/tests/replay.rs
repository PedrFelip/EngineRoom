use engineroom_application::review::engine::parse_info;
use std::process::Command;

fn field(line: &str, key: &str) -> u64 {
    let mut words = line.split_ascii_whitespace();
    if words.any(|word| word == key) {
        words.next().and_then(|n| n.parse().ok()).unwrap_or(0)
    } else {
        0
    }
}

#[test]
fn stockfish_replay() {
    std::fs::create_dir_all("target").unwrap();
    let exe = "target/uci-replay";
    assert!(
        Command::new("blood")
            .args(["build", "uci.replay.main", "-o", exe])
            .status()
            .unwrap()
            .success()
    );
    for name in ["start", "multi", "mate", "terminal", "bounds", "recovery"] {
        let path = format!("fixtures/{name}.uci");
        let input = std::fs::read_to_string(&path).unwrap();
        let output = Command::new(exe).arg(&path).output().unwrap();
        assert!(output.status.success(), "{path}: {:?}", output.status);
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.lines().count(), input.lines().count(), "{path}");
        let mut scores = 0;
        let mut moves = 0;
        let mut ranks = std::collections::BTreeSet::new();
        for (i, (line, actual)) in input.lines().zip(text.lines()).enumerate() {
            let context = format!("{path}:{} {line}", i + 1);
            let expected = if line.starts_with("bestmove ") {
                moves += 1;
                if name == "recovery" {
                    "bestmove e2e4".to_owned()
                } else {
                    line.trim().to_owned()
                }
            } else if line.starts_with("info string ") {
                assert!(parse_info(line).is_none(), "{context}");
                "unscored".to_owned()
            } else if name == "recovery" && parse_info(line).is_none() {
                "invalid".to_owned()
            } else if line.contains("upperbound") || line.contains("lowerbound") {
                // Synthetic aspiration failures must not be published as exact scores.
                assert!(parse_info(line).is_none(), "{context}");
                match (name, i) {
                    ("bounds", 0) => "upperbound 15 1 -29 400 3 a2a4".to_owned(),
                    ("bounds", 1) => "lowerbound 15 1 99997 900 5 e2e4".to_owned(),
                    _ => panic!("unexpected bound: {context}"),
                }
            } else {
                let raw = parse_info(line).expect(&context);
                scores += 1;
                ranks.insert(raw.multipv);
                let mut row = format!(
                    "exact {} {} {} {} {}",
                    raw.depth.unwrap(),
                    raw.multipv,
                    raw.cp,
                    field(line, "nodes"),
                    field(line, "time")
                );
                for mv in raw.pv {
                    row.push(' ');
                    row.push_str(&mv.to_string());
                }
                row
            };
            assert_eq!(actual, expected, "{context}");
        }
        assert_eq!(moves, 1, "{path}");
        assert!(scores > 0, "{path}");
        assert_eq!(ranks.len(), if name == "multi" { 4 } else { 1 });
        println!("{name}: {scores} exact scores, {moves} bestmove");
    }
}
