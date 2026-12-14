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
//!
//! Source checks are lexical: comments and string literals are removed,
//! items gated by `#[cfg(test)]` and test-only files are skipped, and
//! names match whole identifiers. A renamed alias defined inside an
//! allowed file (`pub type Client = ChessComHttp;`) is out of reach and is
//! left to review.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use toml::{Table, Value};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn manifest(path: &Path) -> Table {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .parse()
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Internal (`engineroom-*`) crates a manifest depends on outside
/// `[dev-dependencies]`: `[dependencies]`, `[build-dependencies]` and their
/// target-specific tables, following `package = "…"` renames, including
/// those inherited with `workspace = true` from `[workspace.dependencies]`.
fn internal_dependencies(table: &Table, workspace: &Table) -> BTreeSet<String> {
    let inherited = workspace
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(Value::as_table);
    let collect = |deps: Option<&Value>, found: &mut BTreeSet<String>| {
        for (name, spec) in deps.and_then(Value::as_table).into_iter().flatten() {
            let spec = if spec.get("workspace").and_then(Value::as_bool) == Some(true) {
                inherited.and_then(|deps| deps.get(name)).unwrap_or(spec)
            } else {
                spec
            };
            let package = spec.get("package").and_then(Value::as_str).unwrap_or(name);
            if package.starts_with("engineroom-") {
                found.insert(package.to_owned());
            }
        }
    };
    let mut found = BTreeSet::new();
    for key in ["dependencies", "build-dependencies"] {
        collect(table.get(key), &mut found);
        for target in table
            .get("target")
            .and_then(Value::as_table)
            .into_iter()
            .flat_map(|targets| targets.values())
        {
            collect(target.get(key), &mut found);
        }
    }
    found
}

#[test]
fn crate_graph_points_inward_outside_dev_dependencies() {
    let root = workspace();
    let expected: BTreeMap<&str, &[&str]> = BTreeMap::from([
        ("crates/engineroom-application", &[][..]),
        ("crates/engineroom-sqlite", &["engineroom-application"][..]),
        ("crates/engineroom-uci", &["engineroom-application"][..]),
        ("crates/engineroom-ui", &[][..]),
        (
            "crates/engineroom-backend",
            &[
                "engineroom-application",
                "engineroom-sqlite",
                "engineroom-uci",
            ][..],
        ),
        // The desktop app reaches infrastructure only through the backend.
        (".", &["engineroom-backend", "engineroom-ui"][..]),
    ]);
    // A new member must be placed in the graph above before it builds.
    let workspace = manifest(&root.join("Cargo.toml"));
    let members: BTreeSet<&str> = workspace["workspace"]["members"]
        .as_array()
        .expect("workspace members")
        .iter()
        .filter_map(Value::as_str)
        .chain(["."])
        .collect();
    assert_eq!(
        members,
        expected.keys().copied().collect(),
        "membros do workspace sem direção declarada neste teste"
    );
    for (dir, allowed) in expected {
        let found =
            internal_dependencies(&manifest(&root.join(dir).join("Cargo.toml")), &workspace);
        let allowed: BTreeSet<String> = allowed.iter().map(|&name| name.to_owned()).collect();
        assert_eq!(
            found, allowed,
            "{dir}: dependências internas fora da direção permitida"
        );
    }
}

/// Whether the `r` at `i` starts a raw (byte) string rather than ending an
/// identifier: preceded by nothing, a non-identifier, or a lone `b`.
fn raw_prefix(chars: &[char], i: usize) -> bool {
    let ident = |k: usize| k < chars.len() && identifier(chars[k]);
    match i.checked_sub(1) {
        None => true,
        Some(p) if chars[p] == 'b' => p.checked_sub(1).is_none_or(|q| !ident(q)),
        Some(p) => !ident(p),
    }
}

/// Replaces comments and string/char literals with spaces (keeping line
/// breaks), so braces and names inside them are never seen.
fn strip_comments_and_literals(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(chars[i]));
                    i += 1;
                }
            }
        } else if c == 'r' && matches!(next, Some('"' | '#')) && raw_prefix(&chars, i) {
            // Raw string: r"…", r#"…"#, br#"…"#, …
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            j += 1;
            let closes =
                |k: usize| chars[k] == '"' && (1..=hashes).all(|h| chars.get(k + h) == Some(&'#'));
            while j < chars.len() && !closes(j) {
                out.push(blank(chars[j]));
                j += 1;
            }
            i = j + 1 + hashes;
            out.push_str("\"\"");
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                if let Some(&skipped) = chars.get(i) {
                    out.push(blank(skipped));
                }
                i += 1;
            }
            i += 1;
            out.push_str("\"\"");
        } else if c == '\'' && (next == Some('\\') || chars.get(i + 2) == Some(&'\'')) {
            // Char literal ('x', '\n', '\u{…}'); a lifetime has no closing quote.
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.push_str("' '");
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Whether the attribute starting at `rest` (after `#[`) gates on `test`
/// alone or together with other conditions (`all(test, …)`).
fn test_only_cfg(rest: &str) -> Option<usize> {
    let end = rest.find(']')?;
    let attribute: String = rest[..end].split_whitespace().collect();
    (attribute == "cfg(test)" || attribute.starts_with("cfg(all(test,")).then_some(end + 1)
}

/// Removes items gated by a test-only `#[cfg(…)]`: a `use`, a field or
/// struct-literal entry (ends at `;` or `,`), a block item (ends at its
/// closing brace), or the last entry of a list (ends before the enclosing
/// delimiter closes).
fn production_code(source: &str) -> String {
    let code = strip_comments_and_literals(source);
    let mut out = String::with_capacity(code.len());
    let mut rest = code.as_str();
    while let Some(start) = rest.find("#[") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(attribute) = test_only_cfg(after) else {
            out.push_str("#[");
            rest = after;
            continue;
        };
        let item = &after[attribute..];
        let mut depth = 0i32;
        let mut angle = 0i32;
        let mut end = item.len();
        let mut previous = ' ';
        for (offset, c) in item.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth < 0 {
                        end = offset;
                        break;
                    }
                    if depth == 0 && c == '}' {
                        end = offset + 1;
                        break;
                    }
                }
                // Generic parameters at the item's top level (`fn f<A, B>`).
                // `<<` is a shift, not two generic openings.
                '<' if depth == 0 && previous == '<' => angle -= 1,
                '<' if depth == 0 => angle += 1,
                '>' if depth == 0 && previous != '-' && previous != '=' => angle -= 1,
                // No `;` fits inside a generic list, so it always ends the item.
                ';' if depth == 0 => {
                    end = offset + 1;
                    break;
                }
                ',' if depth == 0 && angle <= 0 => {
                    end = offset + 1;
                    break;
                }
                _ => {}
            }
            previous = c;
        }
        rest = &item[end..];
    }
    out.push_str(rest);
    out
}

/// Test-only files: `tests.rs`, `*_tests.rs`, `test_*.rs`, `*_test.rs`,
/// anything under a `tests` directory, and modules declared as
/// `#[cfg(test)] mod name;` by their parent.
fn test_file_name(stem: &str) -> bool {
    stem == "tests"
        || stem.ends_with("_tests")
        || stem.starts_with("test_")
        || stem.ends_with("_test")
}

/// Modules declared by `source` under a test-only cfg.
fn test_modules(source: &str) -> BTreeSet<String> {
    let code = strip_comments_and_literals(source);
    let mut modules = BTreeSet::new();
    let mut rest = code.as_str();
    while let Some(start) = rest.find("#[") {
        rest = &rest[start + 2..];
        if let Some(end) = test_only_cfg(rest) {
            let mut words = rest[end..].split_whitespace();
            if let (Some("mod"), Some(name)) = (words.next(), words.next()) {
                modules.insert(name.trim_end_matches([';', '{']).to_owned());
            }
        }
    }
    modules
}

/// Production Rust sources under `dir` (code already stripped).
fn production_sources(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let mut skipped = BTreeSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let mut entries: Vec<PathBuf> = fs::read_dir(&current)
            .expect("read source directory")
            .map(|entry| entry.expect("directory entry").path())
            .collect();
        entries.sort();
        // Child modules of `foo.rs` live in `foo/`; of `mod.rs`, `lib.rs`
        // and `main.rs`, in the same directory.
        for path in &entries {
            let Some(stem) = path.file_stem().and_then(|n| n.to_str()) else {
                continue;
            };
            if path.extension().is_some_and(|ext| ext == "rs") {
                let source = fs::read_to_string(path).expect("read source");
                let base = if matches!(stem, "mod" | "lib" | "main") {
                    current.clone()
                } else {
                    current.join(stem)
                };
                for module in test_modules(&source) {
                    skipped.insert(base.join(format!("{module}.rs")));
                    skipped.insert(base.join(&module));
                }
            }
        }
        for path in entries {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let stem = path.file_stem().and_then(|n| n.to_str()).unwrap_or("");
            if skipped.contains(&path) {
                continue;
            }
            if path.is_dir() {
                if name != "tests" {
                    pending.push(path);
                }
            } else if name.ends_with(".rs") && !test_file_name(stem) {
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

fn identifier(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Byte offsets where `name` occurs as a whole identifier.
fn occurrences<'a>(code: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    code.match_indices(name).filter_map(move |(offset, _)| {
        let before = code[..offset].chars().next_back();
        let after = code[offset + name.len()..].chars().next();
        (!before.is_some_and(identifier) && !after.is_some_and(identifier)).then_some(offset)
    })
}

/// Collapses any whitespace around `::`, so `crate :: host` and a path
/// wrapped across indented lines read as `crate::host`.
fn normalize_paths(code: &str) -> String {
    let mut normalized = String::with_capacity(code.len());
    let mut parts = code.split("::").peekable();
    while let Some(part) = parts.next() {
        let part = if normalized.ends_with("::") {
            part.trim_start()
        } else {
            part
        };
        if parts.peek().is_some() {
            normalized.push_str(part.trim_end());
            normalized.push_str("::");
        } else {
            normalized.push_str(part);
        }
    }
    normalized
}

/// Asserts that each identifier in `names` appears only in files whose
/// relative path is in `allowed`.
fn confined(base: &Path, names: &[&str], allowed: &[&str]) {
    let mut violations = Vec::new();
    for (path, code) in production_sources(base) {
        let file = relative(&path, base);
        if allowed.contains(&file.as_str()) {
            continue;
        }
        for name in names {
            if occurrences(&code, name).next().is_some() {
                violations.push(format!("{file}: {name}"));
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
    // The concrete adapters are named only by the composition root; the
    // HTTP client is also named where it is defined.
    confined(
        &src,
        &["SqliteRepository", "NativeEngineFactory", "adapters"],
        &["host/adapters.rs", "host/mod.rs"],
    );
    confined(
        &src,
        &["ChessComHttp"],
        &["host/adapters.rs", "host/mod.rs", "imports/http.rs"],
    );
}

#[test]
fn runtime_does_not_depend_on_composition_root() {
    let src = workspace().join("crates/engineroom-backend/src");
    let mut violations = Vec::new();
    for (path, code) in production_sources(&src.join("runtime")) {
        let code = normalize_paths(&code);
        for offset in occurrences(&code, "host") {
            let rest = &code[offset + "host".len()..];
            let resources = rest
                .strip_prefix("::resources")
                .is_some_and(|after| !after.starts_with(identifier));
            if !resources {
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
fn desktop_app_reaches_adapters_only_from_composition_files() {
    let src = workspace().join("crates/engineroom-rune/src");
    confined(
        &src,
        &[
            "adapters",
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
fn production_code_strips_comments_literals_and_test_items() {
    let source = r##"
use a::Kept; // trailing engineroom_sqlite
/* block { engineroom_uci */
const BRACE: &str = "{ engineroom_sqlite";
const RAW: &str = r#"} "host""#;
#[cfg(test)]
use c::{
    Multi,
    Line,
};
#[cfg(test)] use same::Line;
#[cfg(test)]
mod tests {
    use d::Nested;
    const S: &str = "}";
    fn f() { if true { g(); } }
}
#[cfg(test)]
const SHIFT: u32 = 1 << 4;
const AFTER_SHIFT: u8 = 0;
const BYTES: &[u8] = br#"" engineroom_uci"#;
#[cfg(all(test, unix))]
fn unix_only<A, B>(a: A, b: B) -> u8 { 0 }
struct S {
    #[cfg(test)]
    gate: Mutex<Option<u8>>,
    after_gate: u8,
    #[cfg(test)]
    last: u8
}
fn kept<'a>(c: char) -> bool { c == '{' || c == '\'' }
"##;
    let code = production_code(source);
    for kept in [
        "a::Kept",
        "fn kept",
        "after_gate",
        "struct S",
        "c ==",
        "AFTER_SHIFT",
        "BYTES",
    ] {
        assert!(code.contains(kept), "{kept} deveria ficar:\n{code}");
    }
    for removed in [
        "engineroom_sqlite",
        "engineroom_uci",
        "host",
        "c::",
        "Multi",
        "same::Line",
        "d::Nested",
        "g()",
        "unix_only",
        "const SHIFT",
        " gate:",
        "last",
    ] {
        assert!(
            !code.contains(removed),
            "{removed} deveria ser removido:\n{code}"
        );
    }
    // The struct still closes: the last gated field stops at its brace.
    assert_eq!(code.matches('{').count(), code.matches('}').count());
}

#[test]
fn identifiers_match_whole_words_and_normalized_paths() {
    assert_eq!(occurrences("my_rusqlite_helper", "rusqlite").count(), 0);
    assert_eq!(
        occurrences("use rusqlite::Connection;", "rusqlite").count(),
        1
    );
    assert_eq!(
        occurrences("host::adapters as infra", "adapters").count(),
        1
    );
    assert_eq!(
        normalize_paths("crate :: host ::\n        resources"),
        "crate::host::resources"
    );
    assert!(test_modules("#[cfg(test)]\nmod bench;\nmod kept;").contains("bench"));
    assert!(!test_modules("#[cfg(test)]\nmod bench;\nmod kept;").contains("kept"));
}

#[test]
fn manifest_dependencies_follow_renames_targets_and_workspace() {
    let workspace: Table = r#"
        [workspace.dependencies]
        infra = { package = "engineroom-sqlite", path = "x" }
    "#
    .parse()
    .expect("workspace manifest");
    let member: Table = r#"
        [dependencies]
        infra = { workspace = true }
        renamed = { package = "engineroom-uci", path = "y" }
        [dependencies.engineroom-application]
        path = "z"
        [target.'cfg(unix)'.build-dependencies]
        engineroom-ui = { path = "w" }
        [dev-dependencies]
        engineroom-backend = { path = "v" }
    "#
    .parse()
    .expect("member manifest");
    assert_eq!(
        internal_dependencies(&member, &workspace),
        BTreeSet::from(
            [
                "engineroom-application",
                "engineroom-sqlite",
                "engineroom-uci",
                "engineroom-ui"
            ]
            .map(str::to_owned)
        )
    );
}
