// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/core/slang-random-generator.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

pub trait RandomGenerator {
    fn clone_generator(&self) -> Box<dyn RandomGenerator>;
    fn reset(&mut self, seed: i32);
    fn next_int32(&mut self) -> i32;
    fn next_int32s(&mut self, dst: &mut [i32]);

    fn next_uint32(&mut self) -> u32 {
        self.next_int32() as u32
    }
    fn next_positive_int32(&mut self) -> i32 {
        self.next_int32() & i32::MAX
    }
    fn next_positive_int64(&mut self) -> i64 {
        self.next_int64() & i64::MAX
    }
    fn next_int64(&mut self) -> i64 {
        let high = i64::from(self.next_int32());
        // The low word is signed in Slang. A negative low word sets all high bits.
        (high << 32) | i64::from(self.next_int32())
    }
    fn next_unit_float32(&mut self) -> f32 {
        self.next_positive_int32() as f32 * (1.0 / i32::MAX as f32)
    }
    fn next_bool(&mut self) -> bool {
        (self.next_int32() as u8).count_ones() & 1 != 0
    }
    fn next_int32_up_to(&mut self, max: i32) -> i32 {
        debug_assert!(max > 0);
        if max <= 1 {
            0
        } else {
            self.next_positive_int32() % max
        }
    }
    fn next_int64_up_to(&mut self, max: i64) -> i64 {
        debug_assert!(max > 0);
        if max <= 1 {
            0
        } else {
            self.next_positive_int64() % max
        }
    }
    fn next_uint32_in_range(&mut self, min: u32, max: u32) -> u32 {
        let diff = max.saturating_sub(min);
        if diff <= 1 {
            min
        } else {
            self.next_uint32() % diff + min
        }
    }
    fn next_int32_in_range(&mut self, min: i32, max: i32) -> i32 {
        let diff = (i64::from(max.max(min)) - i64::from(min)) as u32;
        if diff <= 1 {
            min
        } else {
            (i64::from(self.next_uint32() % diff) + i64::from(min)) as i32
        }
    }
    /// When the signed span overflows, C++ leaves the result undefined.
    /// Use wrapping arithmetic for a repeatable result in Rust.
    fn next_int64_in_range(&mut self, min: i64, max: i64) -> i64 {
        let diff = max.wrapping_sub(min);
        if diff <= 1 {
            min
        } else {
            (self.next_positive_int64() % diff).wrapping_add(min)
        }
    }
    /// For buffers longer than four bytes, output depends on the destination
    /// address modulo four. An unaligned prefix consumes a separate draw.
    fn next_data(&mut self, dst: &mut [u8]) {
        fn partial(rng: &mut (impl RandomGenerator + ?Sized), bytes: &mut [u8]) {
            if !bytes.is_empty() {
                bytes.copy_from_slice(&rng.next_int32().to_le_bytes()[..bytes.len()]);
            }
        }
        if dst.len() <= 4 {
            return partial(self, dst);
        }
        // SAFETY: Every i32 bit pattern is valid. The middle slice is aligned
        // and all three regions are disjoint within the exclusive byte slice.
        let (prefix, words, suffix) = unsafe { dst.align_to_mut::<i32>() };
        partial(self, prefix);
        if !words.is_empty() {
            self.next_int32s(words);
        }
        partial(self, suffix);
    }
}

impl Clone for Box<dyn RandomGenerator> {
    fn clone(&self) -> Self {
        self.clone_generator()
    }
}

pub type DefaultRandomGenerator = Mt19937RandomGenerator;
pub fn create(seed: i32) -> Box<dyn RandomGenerator> {
    Box::new(DefaultRandomGenerator::new(seed))
}

const ENTRIES: usize = 624;

#[derive(Clone)]
pub struct Mt19937RandomGenerator {
    state: [u32; ENTRIES],
    index: usize,
}

impl Default for Mt19937RandomGenerator {
    fn default() -> Self {
        Self::new(21452)
    }
}

impl Mt19937RandomGenerator {
    pub fn new(seed: i32) -> Self {
        let mut rng = Self {
            state: [0; ENTRIES],
            index: 0,
        };
        rng.reset(seed);
        rng
    }
    fn generate(&mut self) {
        for i in 0..ENTRIES {
            let y = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % ENTRIES] & 0x7fff_ffff);
            self.state[i] = self.state[(i + 397) % ENTRIES]
                ^ (y >> 1)
                ^ if y & 1 != 0 { 2567483615 } else { 0 };
        }
        self.index = 0;
    }
    // Preserve Slang's 15-bit shift mask and return the seeded state
    // before the first twist. Both affect the sequence from the first draw.
    fn temper(mut y: u32) -> i32 {
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0x0efc_6000;
        (y ^ (y >> 18)) as i32
    }
}

impl RandomGenerator for Mt19937RandomGenerator {
    fn clone_generator(&self) -> Box<dyn RandomGenerator> {
        Box::new(self.clone())
    }
    fn reset(&mut self, seed: i32) {
        self.index = 0;
        self.state[0] = seed as u32;
        for i in 1..ENTRIES {
            let previous = self.state[i - 1];
            self.state[i] = (previous ^ (previous >> 30))
                .wrapping_mul(1812433253)
                .wrapping_add(i as u32);
        }
    }
    fn next_int32(&mut self) -> i32 {
        if self.index == ENTRIES {
            self.generate();
        }
        let y = self.state[self.index];
        self.index += 1;
        Self::temper(y)
    }
    fn next_int32s(&mut self, mut dst: &mut [i32]) {
        while !dst.is_empty() {
            if self.index == ENTRIES {
                self.generate();
            }
            let count = dst.len().min(ENTRIES - self.index);
            let (run, remaining) = dst.split_at_mut(count);
            for (value, &word) in run.iter_mut().zip(&self.state[self.index..]) {
                *value = Self::temper(word);
            }
            self.index += count;
            dst = remaining;
        }
    }
}
