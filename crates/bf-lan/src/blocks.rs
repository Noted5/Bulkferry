//! Which blocks of a file are stored.

use crate::message::Range;

/// Files travel in blocks of this size.
pub const BLOCK: usize = 1 << 20;

/// Number of blocks of a file. `None` if the file is too large for the protocol (4 PiB).
pub fn count(size: u64) -> Option<u32> {
    u32::try_from(size.div_ceil(BLOCK as u64)).ok()
}

/// Bytes in one block. Only the last one is shorter.
pub fn length(size: u64, block: u32) -> usize {
    let start = u64::from(block) * BLOCK as u64;
    size.saturating_sub(start).min(BLOCK as u64) as usize
}

/// One bit per block.
#[derive(Debug, Clone, Default)]
pub struct Blocks {
    bits: Vec<u64>,
    total: u32,
    set: u32,
}

impl Blocks {
    pub fn new(total: u32) -> Self {
        Self {
            bits: vec![0; total.div_ceil(64) as usize],
            total,
            set: 0,
        }
    }

    pub fn has(&self, block: u32) -> bool {
        block < self.total && self.bits[block as usize / 64] & (1 << (block % 64)) != 0
    }

    /// Returns `false` if the block was there already or does not exist.
    pub fn insert(&mut self, block: u32) -> bool {
        if block >= self.total || self.has(block) {
            return false;
        }
        self.bits[block as usize / 64] |= 1 << (block % 64);
        self.set += 1;
        true
    }

    pub fn remove(&mut self, block: u32) {
        if self.has(block) {
            self.bits[block as usize / 64] &= !(1 << (block % 64));
            self.set -= 1;
        }
    }

    pub fn is_full(&self) -> bool {
        self.set == self.total
    }

    pub fn ranges(&self) -> Vec<Range> {
        if self.is_full() && self.total > 0 {
            return vec![(0, self.total)];
        }
        crate::message::to_ranges((0..self.total).filter(|&block| self.has(block)))
    }
}

/// The parts of `0..total` that are not in `have`. Overlaps, disorder and nonsense in `have` are fine.
pub fn missing(total: u32, have: &[Range]) -> Vec<Range> {
    let mut have = have.to_vec();
    have.sort_unstable();
    let (mut next, mut gaps) = (0, Vec::new());
    for (from, to) in have {
        if from > next && next < total {
            gaps.push((next, from.min(total)));
        }
        next = next.max(to);
    }
    if next < total {
        gaps.push((next, total));
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn sizes() {
        let block = BLOCK as u64;
        assert_eq!(
            [0, 1, block, block + 1].map(count),
            [Some(0), Some(1), Some(1), Some(2)]
        );
        assert_eq!(count(u64::MAX), None);
        assert_eq!(
            (length(block + 5, 0), length(block + 5, 1), length(block + 5, 2)),
            (BLOCK, 5, 0)
        );
    }

    proptest! {
        #[test]
        fn missing_is_the_opposite_of_have(total in 0u32..300, inserted in proptest::collection::vec(0u32..320, 0..200)) {
            let mut blocks = Blocks::new(total);
            for block in inserted {
                let new = block < total && !blocks.has(block);
                prop_assert_eq!(blocks.insert(block), new);
            }
            let gaps = missing(total, &blocks.ranges());
            for block in 0..total {
                prop_assert_ne!(blocks.has(block), gaps.iter().any(|&(from, to)| (from..to).contains(&block)));
            }
            prop_assert_eq!(gaps.is_empty(), blocks.is_full());
        }

        #[test]
        fn missing_accepts_nonsense(total in 0u32..50, have in proptest::collection::vec((0u32..80, 0u32..80), 0..9)) {
            for (from, to) in missing(total, &have) {
                prop_assert!(from < to && to <= total);
            }
        }
    }
}
