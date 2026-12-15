//! Non-I/O Luau sandbox with hard memory, instruction and wall-clock caps.

use super::{annotations, annotations::Annotation};
use crate::export::ExportError;
use mlua::{Lua, Table, Value, VmState, chunk::ChunkMode};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Built-in annotation policies, bundled as real Luau source.
pub const COACH: &str = include_str!("scripts/coach.luau");
pub const WORKSHEET: &str = include_str!("scripts/worksheet.luau");

/// Maximum accepted custom script size.
pub const MAX_SCRIPT_BYTES: usize = 64 * 1024;
const MEMORY_LIMIT: usize = 8 * 1024 * 1024;
const MAX_INSTRUCTIONS: u64 = 250_000;
const DEADLINE: Duration = Duration::from_millis(80);
const LIMIT_MESSAGE: &str = "limite de execução do script excedido";

/// Only these globals are visible to a script; no I/O or host callbacks exist.
const ALLOWED_GLOBALS: &[&str] = &[
    "assert",
    "error",
    "ipairs",
    "next",
    "pairs",
    "pcall",
    "select",
    "tonumber",
    "tostring",
    "typeof",
    "type",
    "unpack",
    "coroutine",
    "math",
    "string",
    "table",
    "utf8",
];

/// Executes one untrusted script against a read-only input table.
pub(crate) fn run<F>(
    script: &str,
    label: &str,
    move_count: usize,
    build_input: F,
) -> Result<Vec<Annotation>, ExportError>
where
    F: FnOnce(&Lua) -> Result<Table, ExportError>,
{
    if script.len() > MAX_SCRIPT_BYTES {
        return Err(ExportError::Limit(format!(
            "o script deve ter no máximo {} bytes",
            MAX_SCRIPT_BYTES
        )));
    }

    let lua = Lua::new();
    lua.set_memory_limit(MEMORY_LIMIT)
        .map_err(ExportError::from_lua)?;
    lua.sandbox(true).map_err(ExportError::from_lua)?;

    // The wall clock starts when the script actually begins running, not when
    // the bounded input table is still being built on the Rust side.
    let deadline = Arc::new(Mutex::new(None::<Instant>));
    let instructions = Arc::new(AtomicU64::new(0));
    let interrupt_deadline = Arc::clone(&deadline);
    let interrupt_instructions = Arc::clone(&instructions);
    lua.set_interrupt(move |_| {
        let count = interrupt_instructions.fetch_add(1, Ordering::Relaxed);
        let expired = interrupt_deadline
            .lock()
            .expect("export deadline lock poisoned")
            .is_some_and(|started| started.elapsed() > DEADLINE);
        if count >= MAX_INSTRUCTIONS || expired {
            return Err(mlua::Error::runtime(LIMIT_MESSAGE));
        }
        Ok(VmState::Continue)
    });

    let outcome = execute(&lua, script, label, move_count, build_input, &deadline);
    lua.remove_interrupt();
    outcome
}

fn execute<F>(
    lua: &Lua,
    script: &str,
    label: &str,
    move_count: usize,
    build_input: F,
    deadline: &Arc<Mutex<Option<Instant>>>,
) -> Result<Vec<Annotation>, ExportError>
where
    F: FnOnce(&Lua) -> Result<Table, ExportError>,
{
    let base = lua.globals();
    let environment = lua.create_table().map_err(ExportError::from_lua)?;
    for &name in ALLOWED_GLOBALS {
        if let Ok(value) = base.get::<Value>(name)
            && !matches!(value, Value::Nil)
        {
            let value = match (name, value) {
                ("math", Value::Table(math)) => Value::Table(deterministic_math(lua, &math)?),
                (_, value) => value,
            };
            environment
                .set(name, value)
                .map_err(ExportError::from_lua)?;
        }
    }
    let input = build_input(lua)?;
    environment
        .set("input", input)
        .map_err(ExportError::from_lua)?;
    freeze(&environment);

    // Arm the wall-clock deadline immediately before evaluation; building the
    // read-only snapshot above must not consume the script's execution budget.
    *deadline.lock().expect("export deadline lock poisoned") = Some(Instant::now());
    let returned: Value = lua
        .load(script)
        .set_name(format!("={label}"))
        .set_mode(ChunkMode::Text)
        .set_environment(environment)
        .eval()
        .map_err(map_runtime_error)?;
    annotations::parse(returned, move_count)
}

/// Copies `math` without its random generator, so a policy is a pure
/// function of its input: the preview and the exported file always agree.
fn deterministic_math(lua: &Lua, math: &Table) -> Result<Table, ExportError> {
    let copy = lua.create_table().map_err(ExportError::from_lua)?;
    for pair in math.clone().pairs::<Value, Value>() {
        let (key, value) = pair.map_err(ExportError::from_lua)?;
        if matches!(&key, Value::String(name) if matches!(name.to_string_lossy().as_str(), "random" | "randomseed"))
        {
            continue;
        }
        copy.set(key, value).map_err(ExportError::from_lua)?;
    }
    Ok(copy)
}

fn map_runtime_error(error: mlua::Error) -> ExportError {
    if matches!(&error, mlua::Error::RuntimeError(message) if message == LIMIT_MESSAGE) {
        ExportError::Limit(LIMIT_MESSAGE.into())
    } else {
        ExportError::from_lua(error)
    }
}

/// Marks the environment and every nested table read-only before execution.
fn freeze(table: &Table) {
    table.set_readonly(true);
    for pair in table.clone().pairs::<Value, Value>().flatten() {
        if let Value::Table(nested) = pair.1 {
            freeze(&nested);
        }
    }
}
