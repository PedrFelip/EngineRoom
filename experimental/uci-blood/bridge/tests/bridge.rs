use std::process::Command;
use uci_blood_bridge::*;

/// The row `../replay.blood` prints for a line.
fn render(line: &str) -> String {
    if let Ok(m) = parse_bestmove(line.as_bytes()) {
        return match m.ponder {
            Some(p) => format!("bestmove {} ponder {p}", m.best),
            None => format!("bestmove {}", m.best),
        };
    }
    let Ok(info) = parse_info(line.as_bytes()) else {
        return "invalid".into();
    };
    let cp = match info.score {
        None => return "unscored".into(),
        Some(Score::Cp(n)) => n,
        Some(Score::Mate(n)) if n.unsigned_abs() > 100_000 => return "invalid".into(),
        Some(Score::Mate(n)) if n > 0 => 100_000 - n,
        Some(Score::Mate(n)) => -100_000 - n,
    };
    let bound = match info.bound {
        Bound::Exact => "exact",
        Bound::Lower => "lowerbound",
        Bound::Upper => "upperbound",
    };
    let (nodes, time) = (info.nodes.unwrap_or(0), info.time_ms.unwrap_or(0));
    let mut row = format!(
        "{bound} {} {} {cp} {nodes} {time}",
        info.depth, info.multipv
    );
    if let Some(pv) = info.pv {
        row += &format!(" {pv}");
    }
    row
}

/// Every fixture line gives the same result through C as in an all-Blood program.
#[test]
fn fixtures_match_native_blood() {
    let replay = std::env::var("UCI_REPLAY").expect("run ./test.sh");
    let mut lines = 0;
    for entry in std::fs::read_dir("../fixtures").unwrap() {
        let path = entry.unwrap().path();
        let output = Command::new(&replay).arg(&path).output().unwrap();
        assert!(output.status.success(), "{path:?}");
        let expected = String::from_utf8(output.stdout).unwrap();
        let input = std::fs::read_to_string(&path).unwrap();
        let actual: Vec<_> = input
            .lines()
            .filter(|l| !l.is_empty())
            .map(render)
            .collect();
        assert_eq!(actual, expected.lines().collect::<Vec<_>>(), "{path:?}");
        lines += actual.len();
    }
    assert!(lines > 0);
    println!("{lines} fixture lines match");
}

#[test]
fn fields_keep_their_width_and_sign() {
    let line = b"info depth 4294967295 multipv 4294967295 score cp -2147483648 lowerbound nodes 18446744073709551615 time 0 pv e2e4 e7e5 ";
    let info = parse_info(line).unwrap();
    assert_eq!((info.depth, info.multipv), (u32::MAX, u32::MAX));
    assert_eq!(
        (info.score, info.bound),
        (Some(Score::Cp(i32::MIN)), Bound::Lower)
    );
    assert_eq!((info.nodes, info.time_ms), (Some(u64::MAX), Some(0)));
    let pv = info.pv.unwrap();
    assert_eq!(pv, "e2e4 e7e5");
    assert!(
        line.as_ptr_range().contains(&pv.as_ptr()),
        "the PV borrows the caller's line"
    );
    let info = parse_info(b"info score mate 2147483647 upperbound").unwrap();
    assert_eq!(
        (info.score, info.bound),
        (Some(Score::Mate(i32::MAX)), Bound::Upper)
    );
    assert_eq!((info.nodes, info.time_ms, info.pv), (None, None, None));
}

#[test]
fn byte_input_is_checked() {
    assert_eq!(parse_info(b""), Err(Error::Rejected));
    assert_eq!(parse_bestmove(b""), Err(Error::Rejected));
    assert_eq!(parse_info(b"info depth 1 pv \xff"), Err(Error::BadUtf8));
    assert_eq!(parse_bestmove(b"bestmove e2e4 \xc3"), Err(Error::BadUtf8));
    // Length-delimited: an interior NUL doesn't end the line.
    assert_eq!(
        parse_info(b"info depth 1\0 score cp 2"),
        Err(Error::Rejected)
    );
    let line = "info depth 1 pv é".as_bytes();
    assert_eq!(parse_info(line).unwrap().pv, Some("é"));
    // Not at a word boundary, and not NUL-terminated.
    let buffer = b"xinfo depth 12";
    assert_eq!(parse_info(&buffer[1..13]).unwrap().depth, 1);
}

#[test]
fn threads_are_independent() {
    std::thread::scope(|scope| {
        for t in 0..8u32 {
            scope.spawn(move || {
                for i in 0..20_000u32 {
                    let depth = t * 100_000 + i;
                    let line = format!("info depth {depth} score cp {i} pv e2e4 e7e5 g1f3 b8c6");
                    let info = parse_info(line.as_bytes()).unwrap();
                    assert_eq!((info.depth, info.score), (depth, Some(Score::Cp(i as i32))));
                }
            });
        }
    });
}
