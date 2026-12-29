// Compile the private production header parser without changing application visibility.
use std::{env, fs, path::PathBuf};

fn item<'a>(src: &'a str, start: &str) -> &'a str {
    let start = src.find(start).expect("EngineRoom header parser moved");
    let src = &src[start..];
    &src[..src.find("\n}").expect("missing item boundary") + 2]
}

fn main() {
    let path = "../../crates/engineroom-application/src/review/engine.rs";
    println!("cargo:rerun-if-changed={path}");
    let src = fs::read_to_string(path).unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let header = item(&src, "struct InfoHeader {");
    let parser = item(&src, "fn parse_info_header(");
    let words = item(&src, "fn parse_info_words<");
    let baseline = "fn baseline_header(line: &str) -> Option<InfoHeader> {
        parse_info_words(line, line.split_whitespace())
    }";
    fs::write(
        out.join("header.rs"),
        format!("use std::ops::Range;\n{header}\n{parser}\n{words}\n{baseline}\n"),
    )
    .unwrap();
}
