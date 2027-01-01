use std::iter;
use std::panic;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

pub(crate) const AT_ONCE: usize = 8;

pub(crate) fn in_parallel<T: Sync, R: Send>(items: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let work = || {
        iter::from_fn(|| {
            let index = next.fetch_add(1, Ordering::Relaxed);
            items.get(index).map(|item| (index, run(item)))
        })
        .collect::<Vec<(usize, R)>>()
    };

    let mut results: Vec<(usize, R)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..AT_ONCE).map(|_| scope.spawn(work)).collect();
        workers
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|crash| panic::resume_unwind(crash))
            })
            .collect()
    });
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use super::*;

    #[test]
    fn every_item_runs_in_order_and_several_at_once() {
        let everyone_started = Barrier::new(AT_ONCE);
        let items: Vec<usize> = (0..AT_ONCE * 3).collect();
        let results = in_parallel(&items, |item| {
            everyone_started.wait();
            *item
        });
        assert_eq!(results, items);
    }
}
