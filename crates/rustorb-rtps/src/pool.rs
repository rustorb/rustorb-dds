//! Large buffers, kept for reuse (#112, #150).
//!
//! A large sample passes through buffers of its own size: the one a
//! writer serializes it into, kept in the writer's history until every
//! reader has it, and the one a reader puts its DATA_FRAGs together in,
//! kept as [`Octets`] until the sample is taken. Made and freed for each
//! sample, such a buffer costs a page fault for each of its pages
//! whenever the allocator has given the memory back to the system in
//! between (glibc maps and unmaps a block above its mmap threshold, and
//! trims the top of a heap): about 450 faults for each round trip of
//! 1 MiB, which made it 2 to 3 times slower.
//!
//! An `Octets` whose buffer is at least [`MIN`] octets puts the buffer in
//! its [`Pool`] when it goes, and [`Pool::take`] hands it out again. The
//! [`shared`] pool keeps a few, for the samples a reader puts together.
//! A writer has a pool of its own, as large as its history: a KEEP_ALL
//! history frees many samples at once when they are acknowledged, and
//! if most of them are freed, the heap shrinks and grows again for each
//! sample written (about 225 page faults per 1 MiB sample, a fifth less
//! throughput, #150).
//!
//! [`Octets`]: crate::Octets

use std::sync::Mutex;

/// The smallest buffer kept, in octets, but in the [`messages`] pool.
pub const MIN: usize = 64 * 1024;

/// Buffers kept for reuse: at most `max_count` of them, `max_bytes` in
/// all; the oldest go to make room.
#[derive(Debug)]
pub struct Pool {
    /// The buffers, oldest first, and their total capacity.
    bufs: Mutex<(Vec<Vec<u8>>, usize)>,
    min: usize,
    max_count: usize,
    max_bytes: usize,
}

/// The pool of the buffers that readers put samples together in.
static SHARED: Pool = Pool::new(8, 16 * 1024 * 1024);

/// The pool of the buffers of messages sent.
static MESSAGES: Pool = Pool::new(64, 4 * 1024 * 1024).with_min(16 * 1024);

/// The pool of the buffers of the messages that writers build, given
/// back once they are sent. Made and freed for each message, the 48 KiB
/// buffers of a large sample's DATA_FRAGs took the top of the heap, which
/// glibc gave back to the system and took again, a page fault for each
/// page written: about 225 for each 1 MiB sample, a writer a fifth slower
/// (#150).
pub fn messages() -> &'static Pool {
    &MESSAGES
}

/// The pool of the buffers that readers put samples together in, and of
/// [`Octets`](crate::Octets) made from a vector.
pub fn shared() -> &'static Pool {
    &SHARED
}

impl Pool {
    /// A pool of at most `max_count` buffers, `max_bytes` in all.
    pub const fn new(max_count: usize, max_bytes: usize) -> Pool {
        Pool {
            bufs: Mutex::new((Vec::new(), 0)),
            min: MIN,
            max_count,
            max_bytes,
        }
    }

    /// The pool, keeping buffers of `min` octets or more.
    pub const fn with_min(mut self, min: usize) -> Pool {
        self.min = min;
        self
    }

    /// An empty vector with room for at least `capacity` octets: a kept
    /// buffer when one fits (with at most twice the room), else a new one.
    pub fn take(&self, capacity: usize) -> Vec<u8> {
        if capacity >= self.min {
            let mut pool = self.bufs.lock().unwrap_or_else(|e| e.into_inner());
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

    /// Keeps `buf` for [`Self::take`] if it is large enough; the oldest
    /// buffers go to make room.
    pub fn put(&self, buf: Vec<u8>) {
        let size = buf.capacity();
        if size < self.min || size > self.max_bytes || self.max_count == 0 {
            return;
        }
        let gone: Vec<Vec<u8>>;
        {
            let mut pool = self.bufs.lock().unwrap_or_else(|e| e.into_inner());
            let (bufs, bytes) = &mut *pool;
            let mut n = 0;
            let mut freed = 0;
            while bufs.len() - n >= self.max_count || *bytes - freed + size > self.max_bytes {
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

    /// The buffers kept and their total capacity.
    #[cfg(test)]
    fn kept(&self) -> (usize, usize) {
        let pool = self.bufs.lock().unwrap();
        (pool.0.len(), pool.1)
    }
}

/// An empty vector from the [`shared`] pool ([`Pool::take`]).
pub fn take(capacity: usize) -> Vec<u8> {
    SHARED.take(capacity)
}

/// Keeps `buf` in the [`shared`] pool ([`Pool::put`]).
pub fn put(buf: Vec<u8>) {
    SHARED.put(buf)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_large_buffer_comes_back() {
        let pool = Arc::new(Pool::new(4, usize::MAX));
        let size = 3 * MIN + 12_345;
        let mut v = pool.take(size);
        v.extend_from_slice(&[7; 10]);
        let at = v.as_ptr();
        let o = crate::Octets::in_pool(v, pool.clone());
        let s = o.slice(2..4);
        drop(o);
        assert_eq!(pool.kept().0, 0, "still shared by the slice");
        drop(s);
        let again = pool.take(size);
        assert_eq!(again.as_ptr(), at);
        assert!(again.is_empty());
        assert!(again.capacity() >= size);
        // Too large a buffer for the size asked for is not given.
        pool.put(again);
        let small = pool.take(MIN);
        assert_ne!(small.as_ptr(), at);
    }

    #[test]
    fn the_oldest_go_to_make_room() {
        let pool = Pool::new(8, 16 * MIN);
        for _ in 0..3 {
            pool.put(Vec::with_capacity(5 * MIN));
            pool.put(Vec::with_capacity(MIN));
        }
        let (n, bytes) = pool.kept();
        assert!(bytes <= 16 * MIN);
        assert_eq!((n, bytes), (5, 13 * MIN));
        let pool = Pool::new(3, usize::MAX);
        for _ in 0..10 {
            pool.put(Vec::with_capacity(MIN));
        }
        assert_eq!(pool.kept(), (3, 3 * MIN));
    }

    #[test]
    fn small_and_too_large_buffers_are_not_kept() {
        let pool = Pool::new(8, 4 * MIN);
        pool.put(Vec::with_capacity(MIN - 1));
        pool.put(Vec::with_capacity(4 * MIN + 1));
        assert_eq!(pool.kept(), (0, 0));
        let none = Pool::new(0, usize::MAX);
        none.put(Vec::with_capacity(MIN));
        assert_eq!(none.kept(), (0, 0));
    }
}
