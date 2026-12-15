//! JSON-lines report shared by every harness.
use crate::Summary;
use std::{fmt::Write as _, fs::OpenOptions, io::Write as _, path::PathBuf};

/// Environment variable naming the file each record is appended to.
pub const OUT: &str = "ENGINE_ROOM_METRICS_OUT";

/// How a comparison may read a metric.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Wall-clock time: depends on the machine and its load. Informative only.
    Timing,
    /// Nearly deterministic for the same code and input (elements, allocations):
    /// runs may differ by a few bytes.
    Count,
    /// Bytes held by the process: stable on one machine, not a timing.
    Memory,
    /// Depends on thread scheduling (queue depth, events per drain). Informative only.
    Scheduling,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Timing => "timing",
            Self::Count => "count",
            Self::Memory => "memory",
            Self::Scheduling => "scheduling",
        }
    }
}

/// Appends one JSON object per metric to [`OUT`] (if set) and echoes it on stderr.
pub struct Report {
    suite: &'static str,
    out: Option<PathBuf>,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

impl Report {
    #[must_use]
    pub fn from_env(suite: &'static str) -> Self {
        Self {
            suite,
            out: std::env::var_os(OUT).map(PathBuf::from),
        }
    }

    /// Records a distribution (`n`, `p50`, `p95`, `p99`, `max`, `mean`).
    pub fn summary(&self, case: &str, metric: &str, unit: &str, kind: Kind, summary: &Summary) {
        self.emit(&format!(
            "{{\"suite\":\"{}\",\"case\":\"{}\",\"metric\":\"{}\",\"unit\":\"{}\",\"kind\":\"{}\",\"n\":{},\"min\":{},\"p50\":{},\"p95\":{},\"p99\":{},\"max\":{},\"mean\":{}}}",
            escape(self.suite),
            escape(case),
            escape(metric),
            escape(unit),
            kind.as_str(),
            summary.n,
            summary.min,
            summary.p50,
            summary.p95,
            summary.p99,
            summary.max,
            summary.mean,
        ));
    }

    /// Records a single value.
    pub fn value(&self, case: &str, metric: &str, unit: &str, kind: Kind, value: u64) {
        self.emit(&format!(
            "{{\"suite\":\"{}\",\"case\":\"{}\",\"metric\":\"{}\",\"unit\":\"{}\",\"kind\":\"{}\",\"value\":{value}}}",
            escape(self.suite),
            escape(case),
            escape(metric),
            escape(unit),
            kind.as_str(),
        ));
    }

    fn emit(&self, line: &str) {
        eprintln!("metrics {line}");
        if let Some(path) = &self.out {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .unwrap_or_else(|error| panic!("abrir {}: {error}", path.display()));
            writeln!(file, "{line}")
                .unwrap_or_else(|error| panic!("gravar {}: {error}", path.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Samples;

    #[test]
    fn records_are_one_json_object_per_line() {
        let dir = std::env::temp_dir().join(format!("engineroom-metrics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.jsonl");
        let _ = std::fs::remove_file(&path);
        let report = Report {
            suite: "unit",
            out: Some(path.clone()),
        };
        let mut samples = Samples::default();
        samples.push(3);
        report.summary(
            "case \"a\"",
            "frame",
            "us",
            Kind::Timing,
            &samples.summary(),
        );
        report.value("case", "elements", "count", Kind::Count, 42);
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\"case\":\"case \\\"a\\\"\""));
        assert!(lines[0].contains("\"kind\":\"timing\"") && lines[0].contains("\"p99\":3"));
        assert!(lines[1].ends_with("\"value\":42}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
