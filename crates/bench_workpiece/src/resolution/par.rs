//! Data-parallel helpers of the planner: rayon's global pool with the `engine` feature (the simulator), plain
//! loops without it. Every helper keeps the serial result exactly (order-preserving maps, integer sums), so plans
//! stay deterministic.

/// `f(i)` for `i` in `0..n`, in index order.
pub(crate) fn map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync + Send) -> Vec<T> {
    #[cfg(feature = "engine")]
    {
        use rayon::prelude::*;
        (0..n).into_par_iter().with_min_len(1024).map(f).collect()
    }
    #[cfg(not(feature = "engine"))]
    {
        (0..n).map(f).collect()
    }
}

/// The `Some` values of `f(i)` for `i` in `0..n`, in index order.
pub(crate) fn filter_map<T: Send>(n: usize, f: impl Fn(usize) -> Option<T> + Sync + Send) -> Vec<T> {
    #[cfg(feature = "engine")]
    {
        use rayon::prelude::*;
        (0..n).into_par_iter().with_min_len(1024).filter_map(f).collect()
    }
    #[cfg(not(feature = "engine"))]
    {
        (0..n).filter_map(f).collect()
    }
}

/// Sum of `f(i)` for `i` in `0..n`.
pub(crate) fn sum(n: usize, f: impl Fn(usize) -> u64 + Sync + Send) -> u64 {
    #[cfg(feature = "engine")]
    {
        use rayon::prelude::*;
        (0..n).into_par_iter().with_min_len(1024).map(f).sum()
    }
    #[cfg(not(feature = "engine"))]
    {
        (0..n).map(f).sum()
    }
}

/// Unstable sort (callers make every key unique, so the order is deterministic).
pub(crate) fn sort<T: Send>(v: &mut [T], cmp: impl Fn(&T, &T) -> std::cmp::Ordering + Sync) {
    #[cfg(feature = "engine")]
    {
        use rayon::prelude::*;
        v.par_sort_unstable_by(cmp);
    }
    #[cfg(not(feature = "engine"))]
    {
        v.sort_unstable_by(cmp);
    }
}

/// Calls `f(k, a, b, c)` for the `k`-th chunks of `slab` elements of three equally long slices.
pub(crate) fn slabs<A: Send, B: Send, C: Send>(
    slab: usize,
    a: &mut [A],
    b: &mut [B],
    c: &mut [C],
    f: impl Fn(usize, &mut [A], &mut [B], &mut [C]) + Sync + Send,
) {
    if slab == 0 {
        return;
    }
    #[cfg(feature = "engine")]
    {
        use rayon::prelude::*;
        a.par_chunks_mut(slab)
            .zip(b.par_chunks_mut(slab))
            .zip(c.par_chunks_mut(slab))
            .enumerate()
            .for_each(|(k, ((a, b), c))| f(k, a, b, c));
    }
    #[cfg(not(feature = "engine"))]
    {
        for (k, ((a, b), c)) in a.chunks_mut(slab).zip(b.chunks_mut(slab)).zip(c.chunks_mut(slab)).enumerate()
        {
            f(k, a, b, c);
        }
    }
}

/// Calls `f(k, chunk)` for the `k`-th chunk of `size` elements of `a`.
pub(crate) fn chunks<A: Send>(size: usize, a: &mut [A], f: impl Fn(usize, &mut [A]) + Sync + Send) {
    if size == 0 {
        return;
    }
    #[cfg(feature = "engine")]
    {
        use rayon::prelude::*;
        a.par_chunks_mut(size).enumerate().for_each(|(k, c)| f(k, c));
    }
    #[cfg(not(feature = "engine"))]
    {
        for (k, c) in a.chunks_mut(size).enumerate() {
            f(k, c);
        }
    }
}
