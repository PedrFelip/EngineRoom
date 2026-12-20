# Luau annotated-PGN API

`Command::ExportPgn` and `Command::PreviewAnnotations` take an `ExportPolicy`:
the review's player (`focus_side`) and its annotations. **Padrão**
(`Annotations::Standard`) keeps the built-in marks for mistakes and blunders.
The Luau policies run in this module: **Coach** and **Worksheet** are bundled
sources (`scripts/coach.luau`, `scripts/worksheet.luau`); **Personalizado**
runs a local `.luau` file that the backend reads with `Command::LoadLuauScript`
(only `.luau`, at most 64 KiB). `scripts/example_custom.luau` is a usable
example.

A script receives one global, `input`, and must `return` a table. It is executed
in a fresh, read-only Luau VM with only `assert`, `error`, `ipairs`, `next`,
`pairs`, `pcall`, `select`, `tonumber`, `tostring`, `type`, `typeof`, `unpack`,
`coroutine`, `math`, `string`, `table` and `utf8` available. There is no file,
network, engine or host callback. Bytecode is rejected; only text is loaded.
Limits: 8 MiB memory, 80 ms wall clock, 250 000 interrupt ticks, 64 KiB script
source, 96 annotations, 240 characters per comment, four UCI moves per
variation, 2 MiB final PGN. Breaching a limit aborts the export with a message.

## Input

```lua
input = {
  game = {
    white = "…", black = "…", event = "…", result = "*",
    fen = "", -- FEN tag value, empty when the game starts from the standard position
    tags = { { name = "Event", value = "…" }, … }, -- tag pairs in source order, with one normalized Result
  },
  options = {
    maxVariationPlies = 4,
    focusSide = "w" | "b",
    engineLinesAllowed = true | false,
  },
  moves = {
    {
      ply = 1,           -- one-based half-move index in the mainline
      moveNumber = 1,    -- PGN move number at this half-move
      color = "w" | "b",
      san = "e4", uci = "e2e4",
      classification = "book" | "best" | "excellent" | "good"
                     | "inaccuracy" | "mistake" | "blunder",
      cpLoss = 0.0, winPctBefore = 50.0, winPctAfter = 50.0,
      -- Present only when engine-line disclosure is allowed for the policy:
      topLine = { { uci = "g1f3", san = "Nf3" }, … }, -- ≤ 4 legal moves
    },
    …
  },
}
```

`topLine` is **absent** for Worksheet and for custom scripts unless the user
explicitly enables "Permitir linhas do motor no script". Coach receives it. A
restricted script therefore cannot disclose an engine line through comments or
variations. All tables, including nested rows, are read-only.

## Output

```lua
return {
  annotations = {
    {
      ply = 11,                 -- required: mainline half-move to annotate
      nag = "??",               -- optional: !, ?, !!, ??, !?, ?!
      commentBefore = "…",      -- optional: emitted immediately before the move
      commentAfter = "…",       -- optional: emitted immediately after the move
      variation = { "g1f3", "f8c5" }, -- optional: alternative UCI moves
    },
    …
  },
}
```

There is at most one annotation per ply. `variation` is rooted at the position
**before** that ply, so its first UCI move is the alternative to the played
move. Rust parses every UCI move against that position, discards the line at
the first illegal move and regenerates canonical SAN; a line whose first move
is illegal is omitted rather than exported as an empty variation. The `san`
field from `topLine` is for display in the script only. Comments have `{`, `}` and control
characters stripped and are limited in length. NAGs are written as canonical
numeric tokens (`!` → `$1`, `?` → `$2`, `!!` → `$3`, `??` → `$4`, `!?` → `$5`,
`?!` → `$6`).

Rust owns tag/FEN/result preservation, mainline legality, move numbering,
variation placement, output validation and file I/O. Scripts only decide
*which* positions to annotate and *what* to say.

## Inline preview

**Visualizar anotações** on the Summary tab opens a read-only preview of the
selected Luau policy. Preview and export run on the backend export queue and
call the same producer (`luau::produce`): one sandboxed run, one validation
pass and one canonical PGN/SAN. Scripts have no randomness (`math.random` is
removed), so the exported file matches the preview byte for byte. The preview
never writes a file. Results carry a request id, so a stale result is
discarded. Navigation walks only annotated positions in preview-only state and
leaves the review ply, tab and variations untouched. Worksheet shows the
pre-move board and question without the played move, engine line or
evaluation; Coach and custom show the validated NAG, comments and legal
variation SAN. While the preview is open it replaces the trailing inspector.
