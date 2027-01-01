//! THE WORK OF A LINE, where its room asks for work: a number that is
//! dear to find and cheap to check, found FOR THAT LINE and from a value
//! nobody had before a known time.
//!
//! - WHAT IT IS OVER: the digest of the line with the work's number zero
//!   (`crate::clear::room_line_work_of`): the room, the writer, the time,
//!   the text, everything the line signs. Work found for one line is work
//!   for no other, and a line whose text is changed has none.
//! - WHAT IT STARTS FROM: the id of a block of the chain, which the line
//!   names by its number (`crate::wire::RoomWork::block`). Nobody has a
//!   block's id before the block is made, so nobody does the work of a
//!   line before then. Which blocks a line may name is the judge's rule
//!   (`crate::room`).
//! - WHAT IS ASKED: the room's effort, in leading zero bits of a try's
//!   digest ([`meets`]). One more bit is twice the tries.
//!
//! A TRY, for a number: the function of the start value is given 64 bits
//! drawn from the start value, the line and the number; what it answers
//! is hashed with them again; that digest is the try's ([`Work::digest`]).
//!
//! THE FUNCTION ([`Round`]) is different for every start value. It is
//! made of 33 to 63 helpers, each a shuffled sequence of fourteen steps
//! with constants of its own, all drawn from a seed and nothing else:
//!
//! 1. Fill a page of 65,536 bytes from the input.
//! 2. Twice: 48 rounds of every helper in the plan's order, each helper
//!    reading and writing the page; after one round, chosen by the state,
//!    the SHA-256 of the whole page is written into the page and mixed
//!    into the state; then a sweep that rewrites every word of the page.
//! 3. Fold the final value of every word into the two words of the answer.
//!
//! Every loop has a fixed count: the time of a try does not depend on its
//! input. A divisor is never zero and an address never leaves the page.
//! The only floating point is the square root of a whole number below
//! 65,536, and it is worked here in whole numbers ([`root`]), so no
//! machine's float unit has a say: every device answers alike.
//!
//! So a try cannot be made cheap by a circuit built for one function,
//! and it costs a device that checks one line one try: a page of 64 KiB
//! and about a hundred thousand steps.

use crate::keys::hash;
use crate::label::{digest, Label};

const MIN_HELPERS: u32 = 33;
const MAX_HELPERS: u32 = 63;
const PASSES: u32 = 2;
const ROUNDS_PER_PASS: u32 = 48;
const PAGE_BYTES: u32 = 65_536;
const WORDS: u32 = PAGE_BYTES / 8;
const WORD_MASK: u32 = PAGE_BYTES - 8;
const DIGEST_MASK: u32 = PAGE_BYTES - 32;

/// xoshiro256**, started from the seed's four words.
struct Recipe([u64; 4]);

impl Recipe {
    fn new(seed: &[u8; 32]) -> Self {
        let mut state = [0u64; 4];
        for (word, bytes) in state.iter_mut().zip(seed.chunks_exact(8)) {
            *word = u64::from_le_bytes(bytes.try_into().unwrap());
        }
        if state == [0; 4] {
            state[0] = 1;
        }
        Self(state)
    }

    fn next(&mut self) -> u64 {
        let [a, b, c, d] = self.0;
        let result = b.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let d = d ^ b;
        self.0 = [a ^ d, b ^ c ^ a, c ^ a ^ (b << 17), d.rotate_left(45)];
        result
    }

    fn shuffle<T>(&mut self, values: &mut [T]) {
        for i in (1..values.len()).rev() {
            let j = (self.next() % (i + 1) as u64) as usize;
            values.swap(i, j);
        }
    }

    /// A constant whose two top bits differ.
    fn wide(&mut self) -> i64 {
        let bits = self.next();
        let high = (bits >> 63) ^ 1;
        ((bits & !(1 << 62)) | (high << 62)) as i64
    }
}

/// What a helper does to its value `x`, once each, in a shuffled order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Add,
    Multiply,
    Rotate,
    Shift,
    Bits,
    SignedDivide,
    UnsignedRemainder,
    Narrow,
    Choose,
    Branch,
    Read,
    Update,
    Float32,
    Float64,
}

pub(crate) const STEPS: [Step; 14] = [
    Step::Add,
    Step::Multiply,
    Step::Rotate,
    Step::Shift,
    Step::Bits,
    Step::SignedDivide,
    Step::UnsignedRemainder,
    Step::Narrow,
    Step::Choose,
    Step::Branch,
    Step::Read,
    Step::Update,
    Step::Float32,
    Step::Float64,
];

/// One step of a helper: `x ^= mask`, then `step` with `salt`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Turn {
    pub(crate) mask: i64,
    pub(crate) step: Step,
    pub(crate) salt: i64,
}

impl Turn {
    /// The step's shift or rotation: odd, 1 to 63.
    fn shift(&self) -> u32 {
        1 + (self.salt & 62) as u32
    }
}

/// A function, as data.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub(crate) helpers: Vec<[Turn; 14]>,
    /// The order the helpers run in, each once a round.
    pub(crate) order: Vec<u32>,
    /// `high = input ^ start`.
    pub(crate) start: i64,
    /// The fill: `next = rotl(next * fill.0 + fill.1, 27)`, `fill.0` odd.
    pub(crate) fill: (i64, i64),
    /// The sweep's multiplier, odd.
    pub(crate) sweep: i64,
    /// The fold's multiplier, odd.
    pub(crate) fold: i64,
}

impl Plan {
    pub(crate) fn new(seed: &[u8; 32]) -> Self {
        let mut recipe = Recipe::new(seed);
        let count = MIN_HELPERS + (recipe.next() % u64::from(MAX_HELPERS - MIN_HELPERS + 1)) as u32;
        let helpers = (0..count)
            .map(|_| {
                let mut steps = STEPS;
                recipe.shuffle(&mut steps);
                steps.map(|step| Turn {
                    mask: recipe.wide(),
                    step,
                    salt: recipe.wide(),
                })
            })
            .collect();
        let mut order: Vec<_> = (0..count).collect();
        recipe.shuffle(&mut order);
        Plan {
            helpers,
            order,
            start: recipe.wide(),
            fill: (recipe.wide() | 1, recipe.wide()),
            sweep: recipe.wide() | 1,
            fold: recipe.wide() | 1,
        }
    }
}

/// `floor(sqrt(n))`, and what is left: `n - root * root`.
pub(crate) fn whole_root(n: u128) -> (u128, u128) {
    let mut left = n;
    let mut root = 0u128;
    let mut bit = 1u128 << 126;
    while bit > n {
        bit >>= 2;
    }
    while bit != 0 {
        if left >= root + bit {
            left -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    (root, left)
}

/// The square root of `x` (not 0, below 65,536) as IEEE 754 defines it,
/// to the nearest number with a mantissa of `precision` bits: the
/// mantissa with its leading one, and the exponent of that one.
///
/// The root of a whole number is whole or irrational, so it is never
/// half way between two neighbours and "nearest" needs no tie rule.
fn root(x: u32, precision: u32) -> (u64, u32) {
    let exponent = (31 - x.leading_zeros()) / 2;
    // sqrt(x) * 2^(precision - 1 - exponent), which is below
    // 2^precision, as the whole root of a number 2 * that many bits up.
    let (mantissa, left) = whole_root(u128::from(x) << (2 * (precision - 1 - exponent)));
    // Above mantissa + 1/2 exactly when what is left is above the mantissa.
    (mantissa as u64 + u64::from(left > mantissa), exponent)
}

/// The square root of `x` (below 65,536) as a double's bits.
pub(crate) fn root_double(x: u32) -> u64 {
    if x == 0 {
        return 0;
    }
    let (mantissa, exponent) = root(x, 53);
    (u64::from(exponent + 1023) << 52) | (mantissa & ((1 << 52) - 1))
}

/// The square root of `x` (below 65,536) as a single's bits.
pub(crate) fn root_single(x: u32) -> u32 {
    if x == 0 {
        return 0;
    }
    let (mantissa, exponent) = root(x, 24);
    ((exponent + 127) << 23) | (mantissa as u32 & ((1 << 23) - 1))
}

fn get64(page: &[u8], at: u32) -> u64 {
    let at = at as usize;
    u64::from_le_bytes(page[at..at + 8].try_into().unwrap())
}

fn put64(page: &mut [u8], at: u32, word: u64) {
    let at = at as usize;
    page[at..at + 8].copy_from_slice(&word.to_le_bytes());
}

/// The function a seed gives: 64 bits in, two words out. It keeps
/// nothing between two runs (a run fills the page before it reads it).
pub struct Round {
    plan: Plan,
    page: Vec<u8>,
}

impl Round {
    /// `seed`: a hash's output. It is taken as the recipe's state as it is.
    pub fn new(seed: &[u8; 32]) -> Self {
        Round {
            plan: Plan::new(seed),
            page: vec![0; PAGE_BYTES as usize],
        }
    }

    fn helper(&mut self, helper: u32, value: u64) -> u64 {
        let turns: [Turn; 14] = self.plan.helpers[helper as usize];
        let page = &mut self.page;
        let mut s = value;
        for turn in turns {
            let x = s ^ turn.mask as u64;
            let salt = turn.salt as u64;
            let odd = salt | 1;
            let shift = turn.shift();
            let divisor = (x.rotate_right(32) & 0xffff) | 3;
            let place = x as u32 & WORD_MASK;
            let small = x as u32 & 0xffff;
            s = match turn.step {
                Step::Add => x.wrapping_add(salt),
                Step::Multiply => x.wrapping_mul(odd),
                Step::Rotate => x.rotate_left(shift),
                Step::Shift => {
                    x ^ if turn.salt < 0 {
                        ((x as i64) >> shift) as u64
                    } else {
                        x >> shift
                    }
                }
                Step::Bits => {
                    let count = match turn.salt.rem_euclid(3) {
                        0 => x.leading_zeros(),
                        1 => x.trailing_zeros(),
                        _ => x.count_ones(),
                    };
                    x ^ u64::from(count).wrapping_mul(odd)
                }
                Step::SignedDivide => x ^ ((x as i64) / divisor as i64) as u64,
                Step::UnsignedRemainder => x ^ (x % divisor),
                Step::Narrow => {
                    let narrow = (x as u32).rotate_right(shift % 32);
                    x ^ if turn.salt < 0 {
                        narrow as i32 as i64 as u64
                    } else {
                        u64::from(narrow)
                    }
                }
                Step::Choose => x.wrapping_add(if x & 1 != 0 {
                    salt
                } else {
                    x.rotate_right(shift)
                }),
                Step::Branch => {
                    x ^ if x & 1 != 0 {
                        x.wrapping_add(salt)
                    } else {
                        x.wrapping_mul(odd).rotate_right(shift).wrapping_add(salt)
                    }
                }
                Step::Read => {
                    let word = get64(page, place);
                    x.wrapping_add(match turn.salt.rem_euclid(3) {
                        0 => word,
                        1 => word as u32 as i32 as i64 as u64,
                        _ => u64::from(word as u16),
                    })
                }
                Step::Update => {
                    let new = get64(page, place).wrapping_add(x).rotate_left(shift);
                    put64(page, place, new);
                    x ^ new
                }
                Step::Float32 => x ^ u64::from(root_single(small)),
                Step::Float64 => x ^ root_double(small),
            };
        }
        s
    }

    /// The function of `input`: `(low, high)`.
    pub fn run(&mut self, input: u64) -> (u64, u64) {
        let mut low = input;
        let mut high = input ^ self.plan.start as u64;

        // The fill.
        let (multiplier, addend) = (self.plan.fill.0 as u64, self.plan.fill.1 as u64);
        let mut next = high;
        for word in 0..WORDS {
            next = next
                .wrapping_mul(multiplier)
                .wrapping_add(addend)
                .rotate_left(27);
            put64(&mut self.page, word * 8, next);
        }

        for _ in 0..PASSES {
            let checkpoint = high as u32 % ROUNDS_PER_PASS + 1;
            for remaining in (1..=ROUNDS_PER_PASS).rev() {
                for i in 0..self.plan.order.len() {
                    let next = low ^ self.helper(self.plan.order[i], high);
                    low = high;
                    high = next;
                }
                if remaining == checkpoint {
                    let at = low as u32 & DIGEST_MASK;
                    let digest = hash(&self.page);
                    self.page[at as usize..at as usize + 32].copy_from_slice(&digest);
                    let page = &self.page;
                    low = (low ^ get64(page, at)).wrapping_add(get64(page, at + 8));
                    high = (high ^ get64(page, at + 16)).wrapping_add(get64(page, at + 24));
                }
            }

            // The sweep.
            let sweep = self.plan.sweep as u64;
            let page = &mut self.page;
            let mut at = high as u32 & WORD_MASK;
            let stride = (low as u32 & WORD_MASK) | 8;
            for _ in 0..WORDS {
                let word = get64(page, at);
                let other = get64(page, (word ^ high) as u32 & WORD_MASK);
                let next = (word.wrapping_add(low).wrapping_mul(sweep).rotate_left(29) ^ other)
                    .wrapping_add(high);
                put64(page, at, next);
                low = high;
                high = next;
                at = (at + stride) & WORD_MASK;
            }
        }

        // The fold.
        let fold = self.plan.fold as u64;
        for word in 0..WORDS {
            let next = (low ^ get64(&self.page, word * 8))
                .wrapping_mul(fold)
                .rotate_left(31)
                .wrapping_add(high);
            low = high;
            high = next;
        }
        (low, high)
    }
}

/// Whether a try's digest meets an effort: it begins with at least that
/// many zero bits. 0: every digest does. Over 256: none does.
pub fn meets(digest: &[u8; 32], effort: u32) -> bool {
    let mut zeros = 0;
    for byte in digest {
        zeros += byte.leading_zeros();
        if *byte != 0 {
            break;
        }
    }
    zeros >= effort
}

/// The work that starts from one value: the function that value gives,
/// and the tries made with it.
pub struct Work {
    start: [u8; 32],
    round: Round,
}

impl Work {
    /// `start`: the start value, a block's id. The function's seed is its
    /// digest under a label of its own (a block's id begins with the
    /// block's number, which is no hash's output).
    pub fn new(start: &[u8; 32]) -> Self {
        Work {
            start: *start,
            round: Round::new(&digest(Label::WorkStart, start)),
        }
    }

    /// A try's digest. `of`: what the line's work is over
    /// (`crate::clear::room_line_work_of`); `nonce`: the number tried.
    /// The function is given the last 8 bytes, little end first, of the
    /// digest of the start value, `of` and the number; the try's digest
    /// is of those three again and the function's two words.
    pub fn digest(&mut self, of: &[u8; 32], nonce: u64) -> [u8; 32] {
        let mut bytes = [0u8; 88];
        bytes[..32].copy_from_slice(&self.start);
        bytes[32..64].copy_from_slice(of);
        bytes[64..72].copy_from_slice(&nonce.to_le_bytes());
        let drawn = digest(Label::WorkInput, &bytes[..72]);
        let input = u64::from_le_bytes(drawn[24..].try_into().unwrap());
        let (low, high) = self.round.run(input);
        bytes[72..80].copy_from_slice(&low.to_le_bytes());
        bytes[80..].copy_from_slice(&high.to_le_bytes());
        digest(Label::WorkFinal, &bytes)
    }

    /// Whether `nonce` is work of `effort` for `of`: one try.
    pub fn holds(&mut self, of: &[u8; 32], nonce: u64, effort: u32) -> bool {
        meets(&self.digest(of, nonce), effort)
    }

    /// The first number from `first` on, of at most `tries`, that is work
    /// of `effort` for `of`. None: there is none among them.
    pub fn find(&mut self, of: &[u8; 32], effort: u32, first: u64, tries: u32) -> Option<u64> {
        (first..=u64::MAX)
            .take(tries as usize)
            .find(|nonce| self.holds(of, *nonce, effort))
    }
}
