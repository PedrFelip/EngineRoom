//! Dependency-direction checks for the workspace.
//!
//! The layering is: `engineroom-application` (domain and ports) at the
//! bottom; `engineroom-sqlite` and `engineroom-uci` adapt those ports;
//! `engineroom-backend` composes them and exposes the typed runtime API;
//! the Rune app talks only to the backend (and the UI kit). Inside the
//! backend, only `host::adapters` may name the infrastructure crates, and
//! the runtime never reaches the composition root except for the pure
//! resource helpers. These tests read manifests and sources directly, so a
//! new `use` that breaks the direction fails here instead of in review.
use std::{
    fs,
    path::{Path, PathBuf},
};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// Path dependencies named `engineroom-*` in every non-dev dependency
/// table (`[dependencies]`, `[build-dependencies]`, target-specific ones).
fn internal_dependencies(manifest: &Path) -> Vec<String> {
    let text = fs::read_to_string(manifest).expect("read manifest");
    let mut counted = false;
    let mut found = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']');
            counted = header.ends_with("dependencies") && !header.ends_with("dev-dependencies");
            continue;
        }
        if counted
            && line.starts_with("engineroom-")
            && let Some((name, _)) = line.split_once('=')
        {
            found.push(name.trim().to_owned());
        }
    }
    found.sort();
    found
}

#[test]
fn crate_graph_points_inward() {
    let root = workspace();
    let expected: [(&str, &[&str]); 6] = [
        ("crates/engineroom-application/Cargo.toml", &[]),
        (
            "crates/engineroom-sqlite/Cargo.toml",
            &["engineroom-application"],
        ),
        (
            "crates/engineroom-uci/Cargo.toml",
            &["engineroom-application"],
        ),
        ("crates/engineroom-ui/Cargo.toml", &[]),
        (
            "crates/engineroom-backend/Cargo.toml",
            &[
                "engineroom-application",
                "engineroom-sqlite",
                "engineroom-uci",
            ],
        ),
        // The desktop app reaches infrastructure only through the backend.
        ("Cargo.toml", &["engineroom-backend", "engineroom-ui"]),
    ];
    for (manifest, allowed) in expected {
        assert_eq!(
            internal_dependencies(&root.join(manifest)),
            allowed,
            "{manifest}: dependências internas fora da direção permitida"
        );
    }
}

/// Removes comments and items gated by `#[cfg(test)]` so only production
/// code is checked. Brace counting is line based, which is enough for
/// `use` declarations and `mod`/`fn`/`impl` blocks in this codebase.
fn production_code(source: &str) -> String {
    let mut out = String::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed == "#[cfg(test)]" {
            let mut depth = 0i32;
            for item in lines.by_ref() {
                depth += item.matches('{').count() as i32 - item.matches('}').count() as i32;
                let item = item.trim();
                if depth <= 0 && (item.ends_with(';') || item.ends_with('}')) {
                    break;
                }
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Rust sources under `dir`, skipping test-only files and directories.
fn production_sources(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).expect("read source directory") {
            let path = entry.expect("directory entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                if name != "tests" {
                    pending.push(path);
                }
            } else if name.ends_with(".rs") && !name.contains("test") && name != "fixtures.rs" {
                let code = production_code(&fs::read_to_string(&path).expect("read source"));
                files.push((path, code));
            }
        }
    }
    files.sort();
    assert!(!files.is_empty(), "nenhum fonte em {}", dir.display());
    files
}

fn relative(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .expect("source under base")
        .to_string_lossy()
        .replace('\\', "/")
}

/// Asserts that `needles` appear only in files whose relative path is in
/// `allowed`.
fn confined(base: &Path, needles: &[&str], allowed: &[&str]) {
    let mut violations = Vec::new();
    for (path, code) in production_sources(base) {
        let file = relative(&path, base);
        if allowed.contains(&file.as_str()) {
            continue;
        }
        for needle in needles {
            if code.contains(needle) {
                violations.push(format!("{file}: {needle}"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "dependências concretas fora do lugar permitido:\n{}",
        violations.join("\n")
    );
}

#[test]
fn backend_names_infrastructure_only_in_host_adapters() {
    let src = workspace().join("crates/engineroom-backend/src");
    confined(
        &src,
        &["engineroom_sqlite", "engineroom_uci", "rusqlite"],
        &["host/adapters.rs"],
    );
    confined(&src, &["reqwest"], &["imports/http.rs"]);
    // The concrete adapters are named only by the composition root.
    confined(
        &src,
        &[
            "SqliteRepository",
            "NativeEngineFactory",
            "ChessComHttp",
            "adapters::",
        ],
        &["host/adapters.rs", "host/mod.rs", "imports/http.rs"],
    );
}

#[test]
fn runtime_does_not_depend_on_composition_root() {
    let src = workspace().join("crates/engineroom-backend/src");
    let mut violations = Vec::new();
    for (path, code) in production_sources(&src.join("runtime")) {
        for (offset, _) in code.match_indices("host::") {
            if !code[offset..].starts_with("host::resources::") {
                violations.push(relative(&path, &src));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "o runtime só pode usar `host::resources`: {violations:?}"
    );
}

#[test]
fn desktop_app_leaves_engine_protocol_to_the_backend() {
    let src = workspace().join("crates/engineroom-rune/src");
    confined(
        &src,
        &[
            "EngineFactory",
            "EnginePort",
            "engine::parse_info",
            "position startpos",
            "setoption name ",
            "go movetime ",
        ],
        &[],
    );
}

#[test]
fn desktop_app_reaches_adapters_only_from_composition_files() {
    let src = workspace().join("crates/engineroom-rune/src");
    confined(
        &src,
        &[
            "host::adapters",
            "adapters::",
            "SqliteRepository",
            "NativeEngineFactory",
            "ChessComHttp",
            "engineroom_sqlite",
            "engineroom_uci",
        ],
        // Legacy database import at startup.
        &["desktop_paths.rs"],
    );
}

#[test]
fn production_code_strips_comments_and_test_items() {
    let source = "\
use a::Kept;
// use b::Comment;
#[cfg(test)]
use c::{
    Multi,
    Line,
};
#[cfg(test)]
mod tests {
    use d::Nested;
    fn f() { if true { g(); } }
}
fn kept() {}
";
    let code = production_code(source);
    assert!(code.contains("a::Kept"));
    assert!(code.contains("fn kept"));
    for removed in ["b::Comment", "c::", "Multi", "d::Nested", "g()"] {
        assert!(!code.contains(removed), "{removed} deveria ser removido");
    }
}
