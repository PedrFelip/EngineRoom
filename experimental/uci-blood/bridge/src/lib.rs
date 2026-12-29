//! Safe wrapper over the C ABI in `../abi.blood`.

mod ffi {
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct InfoOut {
        pub nodes: u64,
        pub time_ms: u64,
        pub pv_start: u64,
        pub pv_end: u64,
        pub score: i64,
        pub depth: u32,
        pub multipv: u32,
        pub score_kind: u32,
        pub bound: u32,
        pub present: u32,
        pub reserved: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct BestMoveOut {
        pub best_start: u64,
        pub best_end: u64,
        pub ponder_start: u64,
        pub ponder_end: u64,
    }

    // test.sh asserts the same numbers against the header Blood generates.
    const _: () = {
        use std::mem::{align_of, offset_of, size_of};
        assert!(size_of::<InfoOut>() == 64 && align_of::<InfoOut>() == 8);
        assert!(offset_of!(InfoOut, time_ms) == 8 && offset_of!(InfoOut, pv_start) == 16);
        assert!(offset_of!(InfoOut, pv_end) == 24 && offset_of!(InfoOut, score) == 32);
        assert!(offset_of!(InfoOut, depth) == 40 && offset_of!(InfoOut, multipv) == 44);
        assert!(offset_of!(InfoOut, score_kind) == 48 && offset_of!(InfoOut, bound) == 52);
        assert!(offset_of!(InfoOut, present) == 56 && offset_of!(InfoOut, reserved) == 60);
        assert!(size_of::<BestMoveOut>() == 32 && align_of::<BestMoveOut>() == 8);
        assert!(offset_of!(BestMoveOut, best_end) == 8);
        assert!(offset_of!(BestMoveOut, ponder_start) == 16);
        assert!(offset_of!(BestMoveOut, ponder_end) == 24);
    };

    unsafe extern "C" {
        pub fn er_uci_parse_info(line: *const u8, len: usize, out: *mut InfoOut) -> i32;
        pub fn er_uci_parse_bestmove(line: *const u8, len: usize, out: *mut BestMoveOut) -> i32;
        pub fn er_uci_heap_allocs() -> u64;
        pub fn blood_last_trap_code() -> i32;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The parser refused the line.
    Rejected,
    BadUtf8,
    /// Blood trapped. The code is this thread's last trap.
    Trap(i32),
    /// A status or field value this wrapper doesn't know.
    Protocol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Score {
    Cp(i32),
    Mate(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info<'a> {
    pub depth: u32,
    pub multipv: u32,
    pub score: Option<Score>,
    pub bound: Bound,
    pub nodes: Option<u64>,
    pub time_ms: Option<u64>,
    pub pv: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BestMove<'a> {
    pub best: &'a str,
    pub ponder: Option<&'a str>,
}

fn check(status: i32) -> Result<(), Error> {
    match status {
        // SAFETY: takes no arguments and reads a thread-local.
        0 => Err(Error::Trap(unsafe { ffi::blood_last_trap_code() })),
        1 => Ok(()),
        2 => Err(Error::Rejected),
        3 => Err(Error::BadUtf8),
        _ => Err(Error::Protocol),
    }
}

/// Checked slicing, so a wrong offset from Blood is an error and not a bad read.
fn span(line: &[u8], start: u64, end: u64) -> Result<&str, Error> {
    let range = usize::try_from(start).ok().zip(usize::try_from(end).ok());
    range
        .and_then(|(a, b)| line.get(a..b))
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .ok_or(Error::Protocol)
}

pub fn parse_info(line: &[u8]) -> Result<Info<'_>, Error> {
    let mut out = ffi::InfoOut::default();
    // SAFETY: `line` is readable for its length and `out` is exclusive, both for the whole call.
    // Blood keeps neither pointer.
    check(unsafe { ffi::er_uci_parse_info(line.as_ptr(), line.len(), &mut out) })?;
    let value = || i32::try_from(out.score).map_err(|_| Error::Protocol);
    Ok(Info {
        depth: out.depth,
        multipv: out.multipv,
        score: match out.score_kind {
            0 => None,
            1 => Some(Score::Cp(value()?)),
            2 => Some(Score::Mate(value()?)),
            _ => return Err(Error::Protocol),
        },
        bound: match out.bound {
            0 => Bound::Exact,
            1 => Bound::Lower,
            2 => Bound::Upper,
            _ => return Err(Error::Protocol),
        },
        nodes: (out.present & 1 != 0).then_some(out.nodes),
        time_ms: (out.present & 2 != 0).then_some(out.time_ms),
        pv: if out.present & 4 != 0 {
            Some(span(line, out.pv_start, out.pv_end)?)
        } else {
            None
        },
    })
}

pub fn parse_bestmove(line: &[u8]) -> Result<BestMove<'_>, Error> {
    let mut out = ffi::BestMoveOut::default();
    // SAFETY: as in `parse_info`.
    check(unsafe { ffi::er_uci_parse_bestmove(line.as_ptr(), line.len(), &mut out) })?;
    Ok(BestMove {
        best: span(line, out.best_start, out.best_end)?,
        ponder: if out.ponder_start == out.ponder_end {
            None
        } else {
            Some(span(line, out.ponder_start, out.ponder_end)?)
        },
    })
}

/// Blood heap allocations on this thread so far.
pub fn heap_allocs() -> u64 {
    // SAFETY: takes no arguments and reads a thread-local counter.
    unsafe { ffi::er_uci_heap_allocs() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traps_return_to_rust() {
        let mut out = ffi::InfoOut::default();
        // SAFETY: the C entry refuses NULL with a nonzero length before reading it.
        let status = unsafe { ffi::er_uci_parse_info(std::ptr::null(), 4, &mut out) };
        let trap = check(status).unwrap_err();
        println!("NULL line: {trap:?}");
        assert!(matches!(trap, Error::Trap(code) if code != 0));
        // The library still works on this thread, and NULL with length 0 is an empty line.
        assert_eq!(parse_info(b"info depth 3").unwrap().depth, 3);
        // SAFETY: a zero length means NULL is never read.
        let status = unsafe { ffi::er_uci_parse_info(std::ptr::null(), 0, &mut out) };
        assert_eq!(check(status), Err(Error::Rejected));
    }

    #[test]
    fn output_is_reset_on_failure() {
        let mut out = ffi::InfoOut {
            nodes: 7,
            present: 7,
            ..Default::default()
        };
        // SAFETY: valid slice and exclusive output.
        let status = unsafe { ffi::er_uci_parse_info(b"nope".as_ptr(), 4, &mut out) };
        assert_eq!((status, out.nodes, out.present), (2, 0, 0));
    }
}
