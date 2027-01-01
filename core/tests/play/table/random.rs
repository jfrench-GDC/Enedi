//! The faces that a numbered seed gives, as the first tests of the rules drew them.
//!
//! This is MT19937 with a word as its key. Expected faces such as "seed 7's first
//! two d20s are 11 then 5" come from it, so it must never change.

const SIZE: usize = 624;

pub struct Faces {
    words: [u32; SIZE],
    next: usize,
}

impl Faces {
    pub fn from_seed(seed: u32) -> Faces {
        let mut words = [0u32; SIZE];
        words[0] = 19_650_218;
        for at in 1..SIZE {
            let last = words[at - 1];
            words[at] = 1_812_433_253u32
                .wrapping_mul(last ^ (last >> 30))
                .wrapping_add(at as u32);
        }
        let mut at = 1;
        for _ in 0..SIZE {
            let last = words[at - 1];
            words[at] =
                (words[at] ^ (last ^ (last >> 30)).wrapping_mul(1_664_525)).wrapping_add(seed);
            at += 1;
            if at == SIZE {
                words[0] = words[SIZE - 1];
                at = 1;
            }
        }
        for _ in 1..SIZE {
            let last = words[at - 1];
            words[at] = (words[at] ^ (last ^ (last >> 30)).wrapping_mul(1_566_083_941))
                .wrapping_sub(at as u32);
            at += 1;
            if at == SIZE {
                words[0] = words[SIZE - 1];
                at = 1;
            }
        }
        words[0] = 0x8000_0000;
        Faces { words, next: SIZE }
    }

    fn word(&mut self) -> u32 {
        if self.next == SIZE {
            for at in 0..SIZE {
                let mixed =
                    (self.words[at] & 0x8000_0000) | (self.words[(at + 1) % SIZE] & 0x7fff_ffff);
                let odd = if mixed & 1 == 1 { 0x9908_b0df } else { 0 };
                self.words[at] = self.words[(at + 397) % SIZE] ^ (mixed >> 1) ^ odd;
            }
            self.next = 0;
        }
        let mut word = self.words[self.next];
        self.next += 1;
        word ^= word >> 11;
        word ^= (word << 7) & 0x9d2c_5680;
        word ^= (word << 15) & 0xefc6_0000;
        word ^ (word >> 18)
    }

    /// One face of a die with this many sides.
    pub fn throw(&mut self, sides: u32) -> i64 {
        let bits = 32 - sides.leading_zeros();
        loop {
            let drawn = self.word() >> (32 - bits);
            if drawn < sides {
                return i64::from(drawn) + 1;
            }
        }
    }
}

#[test]
fn seed_seven_gives_the_faces_that_the_tests_expect() {
    let first = |sides| {
        let mut faces = Faces::from_seed(7);
        [0; 5].map(|_| faces.throw(sides))
    };
    assert_eq!(first(20)[..2], [11, 5]);
    assert_eq!(first(6), [3, 2, 4, 6, 1]);
}
