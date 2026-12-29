# Calling the Blood parser from Rust

A proof of concept. Nothing in EngineRoom uses it.

```sh
./test.sh                  # needs blood 0.0.20, Clang 16+ and Cargo
./test.sh -- --nocapture
```

The script copies the sources into a temporary Blood workspace, builds a static
and a shared library, and runs the same Rust tests and cost measurement on each.
Plain `cargo test` fails here because it has no library to link.

| File | Role |
|---|---|
| `../bridge.blood` | Copies parser results into flat `@repr(C)` records |
| `abi.blood`, `package.blood` | The `@export` functions, in their own package |
| `src/lib.rs` | Raw declarations and a safe wrapper |
| `tests/bridge.rs` | Behaviour through the C ABI |
| `examples/cost.rs` | Time, allocations and memory growth |
| `examples/corpus.rs` | Stockfish header comparison using engineroom-metrics |

The exports have their own package because `@export` needs an `ffi` manifest
field. Without one, the parser package passes `blood check`, but its tests and
builds are refused.

## Contract

Each call takes a pointer and length, plus a caller-owned output record that is
reset first. Spans are byte offsets into the caller's line. Blood keeps no
pointers and there is nothing to free.

| Status | Meaning |
|---|---|
| 0 | Blood trapped; read `blood_last_trap_code()` on the same thread |
| 1 | Parsed |
| 2 | Rejected by the parser |
| 3 | Not UTF-8 |

Zero has to mean a trap, because that is what Blood's C entry returns for one.
In `present`, 1 is nodes, 2 is time and 4 is the PV.

## Results

Measured 2026-12-23 on a Ryzen 5 3600X, Linux x86-64, with both link modes.

- All 101 fixture lines give the same row through C as an all-Blood program.
- Integer limits, invalid UTF-8, interior NULs, empty input and eight
  concurrent threads behave as expected.
- A NULL line with a nonzero length traps, and Rust gets an error. The process
  and thread carry on.
- 2 million calls with a 1107-byte line added no resident memory.

One run with the static library (the shared one was similar):

| Line | Bytes | p50 | Blood heap allocations |
|---|---|---|---|
| info | 187 | 291 ns | 1 |
| info, long PV | 1107 | 318 ns | 1 |
| bestmove with ponder | 25 | 114 ns | 1 |
| bestmove | 13 | 81 ns | 0 |

Percentiles are over 100 batches of 4096 calls, and include the safe wrapper.
See the [matched corpus comparison](../RESULTS.md) for both linking modes on 68 captured headers.

## Limitations

- **The parser no longer runs allocation-free.** Blood refuses `str` in a C
  signature, and safe application code can't borrow `[u8]` as `str`. Each line
  over 23 bytes is therefore copied to the heap. Avoiding that means changing
  `lib.blood` to parse `[u8]`.
- **Windows is unproven, and EngineRoom ships there.** Blood can't build a
  static library for Windows, so it would need a DLL. That build failed here
  because this machine has no Windows linker.
- **The default build needs AVX2.** `BLOOD_CPU=generic` removed the AVX code
  from the library, but the tests were not run on that build.
- The shared library needs glibc 2.34. EngineRoom's Ubuntu 22.04 runners have 2.35.
- The static library added about 95 KB to a small stripped program. It defines
  about 1,600 global symbols, and linking two Blood archives was not tried.
- Record layouts are written by hand in Rust. `test.sh` checks them against
  Blood's generated header.
- Only the NULL trap was tested. Traps partway through a parse were not, nor
  was either library run under a sanitizer.
- Blood is pre-alpha with no compatibility promise, and every build machine
  would need its compiler and Clang.

## Verdict

It works on Linux, but production integration isn't worth it now. The function
is small, while the cost is a second toolchain in CI, an open Windows question
and unsafe code at the boundary. Look again if the parser takes `[u8]`, the
Windows DLL passes these tests, and the Phase 4 comparison shows a gain that
matters to the app.
