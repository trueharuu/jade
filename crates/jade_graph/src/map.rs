use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::hash::Hasher;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use rayon::prelude::*;

#[derive(Default)]
pub(crate) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        if bytes.len() == 8 {
            self.0 = u64::from_ne_bytes(bytes.try_into().expect("8 bytes"));
        } else {
            for &b in bytes {
                self.0 = self.0.wrapping_mul(0x100_0000_01b3) ^ u64::from(b);
            }
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

type BuildId = BuildHasherDefault<IdHasher>;
type Map<V> = HashMap<u64, V, BuildId>;

pub struct Counter(AtomicU64);

impl Counter {
    #[must_use]
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn inc(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed) + 1
    }

    #[must_use]
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

impl Default for Counter {
    fn default() -> Self {
        Self::new()
    }
}

pub struct ShardedMap<V, const SHARDS: usize> {
    shards: Box<[Mutex<Map<V>>]>,
}

impl<V, const SHARDS: usize> ShardedMap<V, SHARDS> {
    #[must_use]
    pub fn new() -> Self {
        assert!(SHARDS.is_power_of_two());
        let shards =
            std::iter::repeat_with(|| Mutex::new(HashMap::with_hasher(BuildId::default())))
                .take(SHARDS)
                .collect();
        Self { shards }
    }

    #[inline]
    const fn index(key: u64) -> usize {
        (key as usize) & (SHARDS - 1)
    }

    #[inline]
    pub(crate) fn shard(&self, key: u64) -> &Mutex<Map<V>> {
        &self.shards[Self::index(key)]
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.shards
            .iter()
            .map(|s| s.lock().expect("lock").len())
            .sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[must_use]
    pub fn freeze(self) -> FrozenMap<V> {
        let shards = self
            .shards
            .into_vec()
            .into_iter()
            .map(|m| m.into_inner().expect("lock"))
            .collect();
        FrozenMap { shards }
    }
}

impl<V, const SHARDS: usize> Default for ShardedMap<V, SHARDS> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct FrozenMap<V> {
    shards: Box<[Map<V>]>,
}

impl<V> FrozenMap<V> {
    #[inline]
    const fn index(&self, key: u64) -> usize {
        (key as usize) & (self.shards.len() - 1)
    }

    #[must_use]
    pub fn get(&self, key: u64) -> Option<&V> {
        self.shards[self.index(key)].get(&key)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.shards.iter().map(HashMap::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<V: Sync> FrozenMap<V> {
    pub fn par_iter(&self) -> impl ParallelIterator<Item = (&u64, &V)> {
        self.shards.par_iter().flat_map_iter(HashMap::iter)
    }
}
