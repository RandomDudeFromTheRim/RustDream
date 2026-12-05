//! Wake indexing without changing pending-task insertion order or root visibility.

use std::cell::{Cell, Ref, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use super::refcount::{for_each_pending_frame_value, key};
use super::state::{Cont, TaskState};

const INDEX_AT: usize = 512;

pub(crate) struct TaskQueue {
    queue: Queue,
    ordinary_roots: RefCell<HashMap<u64, u32>>,
    roots_current: Cell<bool>,
}

enum Queue {
    Small(Vec<TaskState>),
    Indexed(Indexed),
}

struct Indexed {
    tasks: BTreeMap<u64, TaskState>,
    future: BTreeSet<(u64, u64)>,
    ready: BTreeSet<u64>,
    next: u64,
    now: Option<u64>,
}

impl Default for TaskQueue {
    fn default() -> Self {
        Self { queue: Queue::Small(Vec::new()), ordinary_roots: RefCell::default(), roots_current: Cell::new(false) }
    }
}

impl TaskQueue {
    pub(crate) fn len(&self) -> usize {
        match &self.queue { Queue::Small(tasks) => tasks.len(), Queue::Indexed(index) => index.tasks.len() }
    }

    pub(crate) fn iter(&self) -> Iter<'_> {
        match &self.queue {
            Queue::Small(tasks) => Iter::Small(tasks.iter()),
            Queue::Indexed(index) => Iter::Indexed(index.tasks.values()),
        }
    }

    // Only continuation frames may be changed after insertion; wake keys stay valid.
    pub(crate) fn last_frames_mut(&mut self) -> Option<&mut Vec<Cont>> {
        self.invalidate_roots();
        match &mut self.queue {
            Queue::Small(tasks) => tasks.last_mut().map(|t| &mut t.frames),
            Queue::Indexed(index) => index.tasks.last_entry().map(|e| &mut e.into_mut().frames),
        }
    }

    pub(crate) fn push(&mut self, task: TaskState) {
        self.invalidate_roots();
        if let Queue::Small(tasks) = &mut self.queue {
            if tasks.len() < INDEX_AT { tasks.push(task); return; }
            let old = std::mem::take(tasks);
            self.queue = Queue::Indexed(Indexed {
                tasks: BTreeMap::new(), future: BTreeSet::new(), ready: BTreeSet::new(), next: 0, now: None,
            });
            for task in old { self.push(task); }
        }
        let Queue::Indexed(index) = &mut self.queue else { unreachable!() };
        let sequence = index.next;
        index.next = sequence.checked_add(1).expect("task sequence exhausted");
        if index.now.is_some_and(|now| task.wake <= now) {
            index.ready.insert(sequence);
        } else {
            index.future.insert((task.wake, sequence));
        }
        index.tasks.insert(sequence, task);
    }

    /// Positional cancellation, retained for prompt and native-await resolution.
    pub(crate) fn remove(&mut self, position: usize) -> TaskState {
        self.invalidate_roots();
        let task = match &mut self.queue {
            Queue::Small(tasks) => return tasks.remove(position),
            Queue::Indexed(index) => {
                let sequence = *index.tasks.keys().nth(position).expect("task index out of bounds");
                let task = index.tasks.remove(&sequence).unwrap();
                index.future.remove(&(task.wake, sequence));
                index.ready.remove(&sequence);
                task
            }
        };
        self.reset_empty_index();
        task
    }

    pub(crate) fn pop_due(&mut self, now: u64) -> Option<TaskState> {
        let task = match &mut self.queue {
            Queue::Small(tasks) => {
                let position = tasks.iter().position(|t| t.wake <= now)?;
                let task = tasks.remove(position);
                self.invalidate_roots();
                return Some(task);
            }
            Queue::Indexed(index) => {
                if index.now.is_some_and(|previous| now < previous) {
                    index.ready.clear();
                    index.future = index.tasks.iter().map(|(&id, task)| (task.wake, id)).collect();
                }
                index.now = Some(now);
                while let Some(&(wake, sequence)) = index.future.first() {
                    if wake > now { break; }
                    index.future.pop_first();
                    index.ready.insert(sequence);
                }
                // Earliest insertion among ALL eligible tasks, not earliest wake.
                // Frames remain in `tasks` until this exact removal, including
                // ready frames inspected by refcount or cancelled by a callback.
                index.ready.pop_first().map(|id| index.tasks.remove(&id).unwrap())
            }
        };
        if task.is_some() {
            self.invalidate_roots();
        }
        self.reset_empty_index();
        task
    }

    fn invalidate_roots(&mut self) {
        self.roots_current.set(false);
    }

    /// Cache raw IDs and multiplicities, not canonical owners: an explicitly
    /// deleted object can invalidate its view without touching this queue.
    pub(super) fn ordinary_roots(&self) -> Ref<'_, HashMap<u64, u32>> {
        if !self.roots_current.get() {
            let mut roots = self.ordinary_roots.borrow_mut();
            roots.clear();
            for task in self.iter() {
                for cont in &task.frames {
                    for_each_pending_frame_value(cont, |value| {
                        if matches!(value.tag, 0x28 | 0x29) {
                            *roots.entry(key(value)).or_insert(0) += 1;
                        }
                    });
                }
            }
            self.roots_current.set(true);
        }
        self.ordinary_roots.borrow()
    }

    fn reset_empty_index(&mut self) {
        if matches!(&self.queue, Queue::Indexed(index) if index.tasks.is_empty()) {
            *self = Self::default();
        }
    }
}

pub(crate) enum Iter<'a> {
    Small(std::slice::Iter<'a, TaskState>),
    Indexed(std::collections::btree_map::Values<'a, u64, TaskState>),
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a TaskState;
    fn next(&mut self) -> Option<Self::Item> {
        match self { Self::Small(iter) => iter.next(), Self::Indexed(iter) => iter.next() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(wake: u64, id: u32) -> TaskState {
        TaskState { world_export: None, frames: Vec::new(), wake, winget: Some(id), prompt: None }
    }

    fn snapshot(queue: &TaskQueue) -> Vec<(u64, Option<u32>)> {
        queue.iter().map(|t| (t.wake, t.winget)).collect()
    }

    #[test]
    fn matches_vector_through_cancellation_reentry_and_clock_changes() {
        let mut queue = TaskQueue::default();
        let mut vector = Vec::new();
        let mut rng = 42u64;
        for id in 0..5000 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            let wake = if id % 11 == 0 { u64::MAX } else { (rng >> 32) % 100 };
            queue.push(task(wake, id));
            vector.push(task(wake, id));
            if id % 3 == 0 {
                let now = (rng >> 48) % 100;
                let expected = vector.iter().position(|t| t.wake <= now).map(|p| vector.remove(p));
                assert_eq!(queue.pop_due(now).map(|t| t.winget), expected.map(|t| t.winget));
            }
            if id % 7 == 0 && !vector.is_empty() {
                let p = (rng as usize) % vector.len();
                assert_eq!(queue.remove(p).winget, vector.remove(p).winget);
            }
            assert_eq!(snapshot(&queue), vector.iter().map(|t| (t.wake, t.winget)).collect::<Vec<_>>());
        }
        while !vector.is_empty() {
            assert_eq!(queue.pop_due(u64::MAX).unwrap().winget, vector.remove(0).winget);
        }
        assert_eq!(queue.len(), 0);
        assert!(matches!(queue.queue, Queue::Small(_)));
    }

    #[test]
    fn eligible_order_is_insertion_order_and_ready_roots_remain_visible() {
        let mut queue = TaskQueue::default();
        let count = INDEX_AT as u32 + 37;
        for id in 0..count { queue.push(task(u64::from(count - id), id)); }
        assert!(matches!(queue.queue, Queue::Indexed(_)));
        assert_eq!(queue.pop_due(u64::from(count)).unwrap().winget, Some(0));
        assert_eq!(queue.len(), count as usize - 1);
        assert_eq!(queue.iter().next().unwrap().winget, Some(1));
        queue.push(task(0, count));
        assert_eq!(queue.remove(0).winget, Some(1));
        assert_eq!(queue.pop_due(u64::from(count)).unwrap().winget, Some(2));
    }

    #[test]
    #[ignore = "release queue crossover benchmark; run explicitly with --ignored --nocapture"]
    fn benchmark_queue_sizes() {
        use std::{hint::black_box, time::Instant};
        for (size, repetitions) in [(8, 10000), (64, 2000), (128, 1000), (512, 100), (2048, 10)] {
            let mut times = [Vec::new(), Vec::new()];
            for run in 0..3 {
                for indexed in if run % 2 == 0 { [false, true] } else { [true, false] } {
                    let started = Instant::now();
                    let mut checksum = 0u64;
                    for _ in 0..repetitions {
                        if indexed {
                            let mut queue = TaskQueue::default();
                            for id in 0..size { queue.push(task(1, id)); }
                            while let Some(task) = queue.pop_due(1) { checksum += u64::from(black_box(task.winget.unwrap())); }
                        } else {
                            let mut queue = Vec::new();
                            for id in 0..size { queue.push(task(1, id)); }
                            while let Some(p) = queue.iter().position(|t| t.wake <= 1) {
                                checksum += u64::from(black_box(queue.remove(p).winget.unwrap()));
                            }
                        }
                    }
                    assert_eq!(checksum, u64::from(size) * u64::from(size - 1) / 2 * repetitions);
                    times[usize::from(indexed)].push(started.elapsed().as_secs_f64());
                }
            }
            println!("size={size} repetitions={repetitions} vector_seconds={:?} indexed_seconds={:?}", times[0], times[1]);
        }
    }

    #[test]
    #[ignore = "release queue microbenchmark; run explicitly with --ignored --nocapture"]
    fn benchmark_sleeper_burst() {
        use std::{hint::black_box, time::Instant};
        let mut before = Vec::new();
        let mut after = Vec::new();
        for run in 0..3 {
            for indexed in if run % 2 == 0 { [false, true] } else { [true, false] } {
                let started = Instant::now();
                let mut checksum = 0u64;
                if indexed {
                    let mut queue = TaskQueue::default();
                    for id in 0..16000 { queue.push(task(if id < 8000 { 100 } else { 1 }, id)); }
                    while let Some(task) = queue.pop_due(1) { checksum += u64::from(black_box(task.winget.unwrap())); }
                    while let Some(task) = queue.pop_due(100) { checksum += u64::from(black_box(task.winget.unwrap())); }
                    after.push(started.elapsed().as_secs_f64());
                } else {
                    let mut queue = Vec::new();
                    for id in 0..16000 { queue.push(task(if id < 8000 { 100 } else { 1 }, id)); }
                    for now in [1, 100] {
                        while let Some(p) = queue.iter().position(|t| t.wake <= now) {
                            checksum += u64::from(black_box(queue.remove(p).winget.unwrap()));
                        }
                    }
                    before.push(started.elapsed().as_secs_f64());
                }
                assert_eq!(checksum, 15999 * 16000 / 2);
            }
        }
        println!("vector_seconds={before:?} indexed_seconds={after:?}");
    }
}
