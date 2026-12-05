//! Dirty-row bitset between the parser and the renderer.

/// One bit per viewport row.
#[derive(Clone, Debug, Default)]
pub(crate) struct DirtyRows {
    bits: Vec<u64>,
    rows: usize,
}

impl DirtyRows {
    /// A bitset for `rows` rows, all dirty.
    pub(crate) fn new(rows: usize) -> Self {
        let mut d = Self::default();
        d.resize(rows);
        d
    }

    /// Resize to `rows` rows and mark everything dirty.
    pub(crate) fn resize(&mut self, rows: usize) {
        self.rows = rows;
        self.bits.clear();
        self.bits.resize(rows.div_ceil(64), 0);
        self.mark_all();
    }

    /// Mark `row` dirty (out-of-range rows are ignored).
    pub(crate) fn mark(&mut self, row: usize) {
        if row < self.rows {
            self.bits[row / 64] |= 1 << (row % 64);
        }
    }

    /// Mark every row dirty.
    pub(crate) fn mark_all(&mut self) {
        for (i, word) in self.bits.iter_mut().enumerate() {
            let remaining = self.rows - i * 64;
            *word = if remaining >= 64 {
                u64::MAX
            } else {
                (1u64 << remaining) - 1
            };
        }
    }

    /// Return the dirty rows in ascending order and clear the set.
    pub(crate) fn drain(&mut self) -> Vec<usize> {
        let mut rows = Vec::new();
        for (i, word) in self.bits.iter_mut().enumerate() {
            let mut w = std::mem::take(word);
            while w != 0 {
                rows.push(i * 64 + w.trailing_zeros() as usize);
                w &= w - 1;
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_drain_cycle() {
        let mut d = DirtyRows::new(70);
        assert_eq!(d.drain(), (0..70).collect::<Vec<_>>());
        assert!(d.drain().is_empty());
        d.mark(3);
        d.mark(65);
        d.mark(3);
        d.mark(500);
        assert_eq!(d.drain(), vec![3, 65]);
        d.resize(2);
        assert_eq!(d.drain(), vec![0, 1]);
    }
}
