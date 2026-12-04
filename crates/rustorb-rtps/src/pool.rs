//! A few large buffers, kept for reuse (#112).
//!
//! A large sample passes through buffers of its own size: the one a
//! reader puts its DATA_FRAGs together in, kept as [`Octets`] until the
//! sample is taken. Made and freed for each sample, such a buffer costs a
//! page fault for each of its pages whenever the allocator has given the
//! memory back to the system in between (glibc maps and unmaps a block
//! above its mmap threshold, and trims the top of a heap): about 450
//! faults for each round trip of 1 MiB, which made it 2 to 3 times slower.
//! An `Octets` whose buffer is at least [`MIN`] octets puts the buffer
//! here when it goes, and [`take`] hands it out again.
//!
//! [`Octets`]: crate::Octets

use std::sync::Mutex;

/// The smallest buffer kept, in octets.
pub const MIN: usize = 64 * 1024;
/// The most buffers kept.
const MAX_COUNT: usize = 8;
/// The most octets kept in all.
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// The buffers, oldest first, and their total capacity.
static POOL: Mutex<(Vec<Vec<u8>>, usize)> = Mutex::new((Vec::new(), 0));

/// An empty vector with room for at least `capacity` octets: a kept
/// buffer when one fits (with at most twice the room), else a new one.
pub fn take(capacity: usize) -> Vec<u8> {
    if capacity >= MIN {
        let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
        let (bufs, bytes) = &mut *pool;
        let best = bufs
            .iter()
            .enumerate()
            .filter(|(_, b)| (capacity..=capacity.saturating_mul(2)).contains(&b.capacity()))
            .min_by_key(|(_, b)| b.capacity())
            .map(|(i, _)| i);
        if let Some(i) = best {
            let mut b = bufs.remove(i);
            *bytes -= b.capacity();
            b.clear();
            return b;
        }
    }
    Vec::with_capacity(capacity)
}

/// Keeps `buf` for [`take`] if it is large enough; the oldest buffers
/// go to make room.
pub fn put(buf: Vec<u8>) {
    let size = buf.capacity();
    if !(MIN..=MAX_BYTES).contains(&size) {
        return;
    }
    let gone: Vec<Vec<u8>>;
    {
        let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
        let (bufs, bytes) = &mut *pool;
        let mut n = 0;
        let mut freed = 0;
        while bufs.len() - n >= MAX_COUNT || *bytes - freed + size > MAX_BYTES {
            freed += bufs[n].capacity();
            n += 1;
        }
        gone = bufs.drain(..n).collect();
        *bytes = *bytes - freed + size;
        bufs.push(buf);
    }
    // Freed without the lock.
    drop(gone);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test of the pool at a time: they share it.
    static ONE: Mutex<()> = Mutex::new(());

    fn one() -> std::sync::MutexGuard<'static, ()> {
        ONE.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn a_large_buffer_comes_back() {
        let _one = one();
        // Other tests of the crate share the pool: a size of its own.
        let size = 5 * 1024 * 1024 + 12_345;
        let mut v = take(size);
        v.extend_from_slice(&[7; 10]);
        let at = v.as_ptr();
        let o = crate::Octets::from(v);
        let s = o.slice(2..4);
        drop(o);
        let other = take(size);
        assert_ne!(other.as_ptr(), at, "still shared by the slice");
        drop(other);
        drop(s);
        let again = take(size);
        assert_eq!(again.as_ptr(), at);
        assert!(again.is_empty());
        assert!(again.capacity() >= size);
    }

    #[test]
    fn the_oldest_go_to_make_room() {
        let _one = one();
        for _ in 0..3 * MAX_COUNT {
            put(Vec::with_capacity(MAX_BYTES / 3));
            put(Vec::with_capacity(MIN));
        }
        let pool = POOL.lock().unwrap();
        assert!(pool.0.len() <= MAX_COUNT);
        assert_eq!(pool.1, pool.0.iter().map(Vec::capacity).sum::<usize>());
        assert!(pool.1 <= MAX_BYTES);
    }

    #[test]
    fn small_and_too_large_buffers_are_not_kept() {
        let _one = one();
        put(Vec::with_capacity(MIN - 1));
        put(Vec::with_capacity(MAX_BYTES + 1));
        let pool = POOL.lock().unwrap();
        assert!(
            pool.0
                .iter()
                .all(|b| (MIN..=MAX_BYTES).contains(&b.capacity()))
        );
        assert!(pool.0.len() <= MAX_COUNT && pool.1 <= MAX_BYTES);
    }
}
