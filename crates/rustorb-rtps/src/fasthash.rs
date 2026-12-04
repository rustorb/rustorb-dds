//! A cheap hasher for the maps that every sample goes through, keyed by
//! GUIDs and sequence numbers: the default hasher (SipHash) was about a
//! tenth of the user-space work of a small sample's round trip (#111).
//!
//! Their keys are this participant's own writers and readers, the changes
//! of its writers, or the endpoints it matched (whose number its
//! application's topics and QoS bound, and which already cost work per
//! sample each). The maps of what discovery announces (participants and
//! endpoints of any topic) keep the default hasher.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Multiply-rotate hashing, a word at a time.
#[derive(Default, Clone, Copy, Debug)]
pub struct FastHasher(u64);

const K: u64 = 0xf135_7aea_2e62_a9c5;

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(K).rotate_left(26);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        // The table takes its control bits from the top: mix the low bits
        // up.
        self.0.wrapping_mul(K).rotate_left(26)
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for chunk in chunks {
            self.add(u64::from_le_bytes(*chunk));
        }
        if !rest.is_empty() {
            let mut word = [0u8; 8];
            word[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(word));
        }
    }

    #[inline]
    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }

    #[inline]
    fn write_u16(&mut self, n: u16) {
        self.add(u64::from(n));
    }

    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    #[inline]
    fn write_i64(&mut self, n: i64) {
        self.add(n as u64);
    }

    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
}

/// A `HashMap` with [`FastHasher`].
pub type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;
/// A `HashSet` with [`FastHasher`].
pub type FastSet<K> = HashSet<K, BuildHasherDefault<FastHasher>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityId, Guid, GuidPrefix};

    #[test]
    fn spreads_sequential_ids() {
        let mut set = FastSet::default();
        for id in 0..100_000u32 {
            assert!(set.insert(id));
        }
        for id in 0..100_000u32 {
            assert!(set.contains(&id));
        }
        assert!(!set.contains(&100_000));
    }

    #[test]
    fn tells_guids_apart() {
        let mut map: FastMap<Guid, usize> = FastMap::default();
        let guids: Vec<Guid> = (0..1000u32)
            .map(|i| {
                let mut p = [1u8; 12];
                p[8..].copy_from_slice(&(i / 10).to_be_bytes());
                let entity_id = EntityId {
                    entity_key: [0, 0, (i % 10) as u8],
                    entity_kind: crate::entity_kind::USER_WRITER_NO_KEY,
                };
                Guid::new(GuidPrefix(p), entity_id)
            })
            .collect();
        for (i, g) in guids.iter().enumerate() {
            assert!(map.insert(*g, i).is_none());
        }
        for (i, g) in guids.iter().enumerate() {
            assert_eq!(map[g], i);
        }
    }
}
