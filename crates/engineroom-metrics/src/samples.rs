//! Contiguous samples and nearest-rank percentiles.

/// Distribution of one metric over a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    pub n: usize,
    pub min: u64,
    pub p50: u64,
    pub p95: u64,
    pub p99: u64,
    pub max: u64,
    /// Integer mean (rounded down); exact for counts.
    pub mean: u64,
}

/// Samples kept in one contiguous buffer, sized up front by the caller.
#[derive(Debug, Clone, Default)]
pub struct Samples(Vec<u64>);

impl Samples {
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self(Vec::with_capacity(capacity))
    }

    pub fn push(&mut self, value: u64) {
        self.0.push(value);
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn as_slice(&self) -> &[u64] {
        &self.0
    }

    /// Nearest-rank percentiles over a sorted copy; the samples keep their order.
    #[must_use]
    pub fn summary(&self) -> Summary {
        if self.0.is_empty() {
            return Summary::default();
        }
        let mut sorted = self.0.clone();
        sorted.sort_unstable();
        let rank = |p: u64| {
            let n = sorted.len() as u64;
            // Nearest rank: ceil(p/100 * n), 1-based.
            let index = (p * n).div_ceil(100).max(1) - 1;
            sorted[index as usize]
        };
        let total: u128 = sorted.iter().map(|&v| u128::from(v)).sum();
        Summary {
            n: sorted.len(),
            min: sorted[0],
            p50: rank(50),
            p95: rank(95),
            p99: rank(99),
            max: sorted[sorted.len() - 1],
            mean: (total / sorted.len() as u128) as u64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_matches_the_definition() {
        let mut samples = Samples::with_capacity(100);
        for value in (1..=100).rev() {
            samples.push(value);
        }
        let summary = samples.summary();
        assert_eq!(summary.n, 100);
        assert_eq!(summary.min, 1);
        assert_eq!(summary.p50, 50);
        assert_eq!(summary.p95, 95);
        assert_eq!(summary.p99, 99);
        assert_eq!(summary.max, 100);
        assert_eq!(summary.mean, 50);
        assert_eq!(samples.as_slice()[0], 100, "summary must not reorder");
    }

    #[test]
    fn small_and_empty_runs_are_well_defined() {
        assert_eq!(Samples::default().summary(), Summary::default());
        let mut one = Samples::default();
        one.push(7);
        let summary = one.summary();
        assert_eq!((summary.p50, summary.p99, summary.max), (7, 7, 7));
        let mut three = Samples::default();
        for v in [10, 30, 20] {
            three.push(v);
        }
        let summary = three.summary();
        assert_eq!((summary.p50, summary.p95, summary.p99), (20, 30, 30));
    }
}
