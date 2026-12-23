use engineroom_application::review::engine::parse_info;
use std::process::Command;

fn field(line: &str, key: &str) -> u64 {
    let mut words = line.split_ascii_whitespace();
    if words.any(|word| word == key) {
        words.next().unwrap().parse().unwrap()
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
    for name in ["start", "multi", "mate", "terminal"] {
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
                line.trim().to_owned()
            } else if line.starts_with("info string ") {
                assert!(parse_info(line).is_none(), "{context}");
                "unscored".to_owned()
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
