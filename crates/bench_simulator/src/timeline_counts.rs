//! Compact exact timestamp counts. A block can be summed without visiting its points when it fits in one bin.
use bench_types::timeline::DensityBin;
use std::collections::BTreeMap;

const OFFSET_BITS: u32 = 16;
const BLOCK_US: u64 = 1 << OFFSET_BITS;
const COUNT_BITS: u32 = 8;
const INLINE_MAX: u64 = (1 << COUNT_BITS) - 1;

#[derive(Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct TimelineCounts(BTreeMap<u64, Block>);

#[derive(Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
struct Block {
    // Offset in the high 16 bits, record count in the next 8, and step count in the low 8.
    // Zero inline records indicate that this offset uses the overflow map.
    points: Vec<u32>,
    overflow: BTreeMap<u16, DensityBin>,
    total: DensityBin,
}

fn add(bin: &mut DensityBin, records: u64, steps: u64) {
    bin.records += records;
    bin.steps += steps;
}

fn offset(point: u32) -> u16 {
    (point >> OFFSET_BITS) as u16
}

impl Block {
    fn record(&mut self, offset_us: u16, step: bool) {
        let steps = u64::from(step);
        add(&mut self.total, 1, steps);
        let point = u32::from(offset_us) << OFFSET_BITS;
        // Ordinary records append or repeat the last microsecond. A generation reset or an older
        // timestamp from another board can go back into any block.
        let index = if self.points.last().is_none_or(|&last| offset(last) < offset_us) {
            self.points.len()
        } else {
            self.points.partition_point(|&old| offset(old) < offset_us)
        };
        let Some(old) = self.points.get_mut(index).filter(|old| offset(**old) == offset_us) else {
            self.points.insert(index, point | (1 << COUNT_BITS) | steps as u32);
            return;
        };
        let records = u64::from(*old >> COUNT_BITS) & INLINE_MAX;
        let previous_steps = u64::from(*old) & INLINE_MAX;
        match records {
            0 => add(self.overflow.get_mut(&offset_us).expect("overflow count"), 1, steps),
            INLINE_MAX => {
                self.overflow
                    .insert(offset_us, DensityBin { records: records + 1, steps: previous_steps + steps });
                *old = point;
            }
            _ => *old = point | (((records + 1) as u32) << COUNT_BITS) | (previous_steps + steps) as u32,
        }
    }

    fn count(&self, point: u32) -> DensityBin {
        let records = u64::from(point >> COUNT_BITS) & INLINE_MAX;
        if records == 0 {
            self.overflow[&offset(point)]
        } else {
            DensityBin { records, steps: u64::from(point) & INLINE_MAX }
        }
    }
}

impl TimelineCounts {
    pub(crate) fn record(&mut self, time: u64, step: bool) {
        self.0.entry(time / BLOCK_US).or_default().record((time % BLOCK_US) as u16, step);
    }

    pub(crate) fn density(&self, from: u64, to: u64, width: u64, bins: &mut [DensityBin]) {
        let last_bin = bins.len() as u64 - 1;
        let index = |time: u64| ((time - from) / width).min(last_bin) as usize;
        for (&key, block) in self.0.range(from / BLOCK_US..=to / BLOCK_US) {
            let base = key * BLOCK_US;
            let block_end = base + (BLOCK_US - 1);
            if base >= from && block_end <= to && index(base) == index(block_end) {
                add(&mut bins[index(base)], block.total.records, block.total.steps);
                continue;
            }
            let start_offset = from.saturating_sub(base);
            let stop_offset = to - base;
            let start = block.points.partition_point(|&point| u64::from(offset(point)) < start_offset);
            let stop = block.points.partition_point(|&point| u64::from(offset(point)) <= stop_offset);
            for &point in &block.points[start..stop] {
                let count = block.count(point);
                add(&mut bins[index(base + u64::from(offset(point)))], count.records, count.steps);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_point_counts_include_out_of_order_records_and_overflow() {
        let mut counts = TimelineCounts::default();
        let edge = BLOCK_US;
        for (time, step) in [(edge, true), (edge - 1, true), (edge + 1, false), (edge, false)] {
            counts.record(time, step);
        }
        for _ in 0..300 {
            counts.record(edge - 1, true);
        }
        let mut bins = [DensityBin::default(); 2];
        counts.density(edge - 1, edge, 1, &mut bins);
        assert_eq!(bins, [DensityBin { records: 301, steps: 301 }, DensityBin { records: 2, steps: 1 }]);
        let mut max = [DensityBin::default()];
        counts.record(u64::MAX, true);
        counts.density(u64::MAX, u64::MAX, 1, &mut max);
        assert_eq!(max[0], DensityBin { records: 1, steps: 1 });
    }

    #[test]
    fn million_distinct_microseconds_keep_compact_exact_counts() {
        let mut counts = TimelineCounts::default();
        for time in 0..1_000_000 {
            counts.record(time, time % 2 == 0);
        }
        // Measure point-buffer capacity. Blocks add 16 headers and empty overflow maps.
        let point_bytes: usize =
            counts.0.values().map(|block| block.points.capacity() * std::mem::size_of::<u32>()).sum();
        assert_eq!(counts.0.len(), 16);
        assert!(point_bytes <= 4_100_000, "{point_bytes} bytes");
        assert!(counts.0.values().all(|block| block.overflow.is_empty()));
        let mut bins = [DensityBin::default(); 10];
        counts.density(999, 980_998, 98_000, &mut bins);
        assert_eq!(bins, [DensityBin { records: 98_000, steps: 49_000 }; 10]);
    }
}
