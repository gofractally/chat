//! The work of a line (`chat_core::work`): the function a seed gives is
//! the one it was taken from, by known answers; a try is the digest
//! worked apart from this crate; what meets an effort; and work found
//! for one line from one start is work for no other.

use chat_core::work::{meets, root_double, root_single, whole_root, Plan, Round, Work, STEPS};

/// Every square root a function can take, against this machine's own
/// float unit: the whole-number working is IEEE 754's answer.
#[test]
fn a_root_in_whole_numbers_is_the_float_units() {
    for x in 0..65_536u32 {
        assert_eq!(root_double(x), f64::from(x).sqrt().to_bits(), "{x}");
        assert_eq!(root_single(x), (x as f32).sqrt().to_bits(), "{x}");
    }
}

#[test]
fn a_whole_root_is_the_largest_whose_square_fits() {
    for n in (0..100_000u128).chain([u128::MAX >> 8, (1 << 120) - 1, 1 << 119]) {
        let (root, left) = whole_root(n);
        assert_eq!(root * root + left, n);
        assert!(left <= 2 * root);
    }
}

#[test]
fn every_helper_of_a_plan_has_each_step_once() {
    let plan = Plan::new(&[9; 32]);
    assert!((33..=63).contains(&plan.helpers.len()));
    for helper in &plan.helpers {
        for step in STEPS {
            assert_eq!(helper.iter().filter(|turn| turn.step == step).count(), 1);
        }
    }
    let mut order = plan.order.clone();
    order.sort();
    assert_eq!(order, (0..plan.helpers.len() as u32).collect::<Vec<_>>());
    for odd in [plan.fill.0, plan.sweep, plan.fold] {
        assert_eq!(odd & 1, 1);
    }
}

/// KNOWN ANSWERS OF THE FUNCTION, not made by this crate: what the code
/// it was taken from answers for three seeds and three inputs each (that
/// code's plain form of a round with its own SHA-256, built apart).
#[test]
fn the_function_is_the_one_it_was_taken_from() {
    let mut mixed = [0u8; 32];
    for (at, byte) in mixed.iter_mut().enumerate() {
        *byte = (at as u8).wrapping_mul(37) ^ 0xc3;
    }
    type Known = ([u8; 32], usize, [(u64, u64, u64); 3]);
    let known: [Known; 3] = [
        (
            [5; 32],
            34,
            [
                (0, 0xb460_3915_0e05_b364, 0x9f1a_9d0e_2852_0113),
                (77, 0xd0f1_d203_da25_f07c, 0xaab9_a2b9_5d22_1299),
                (u64::MAX, 0xab95_4c56_0351_df21, 0x4407_6cf4_c71a_7516),
            ],
        ),
        (
            [0; 32],
            33,
            [
                (0, 0x456a_23f3_c44c_fddd, 0x77ea_ed69_35cc_f03e),
                (77, 0xe8d7_582b_e417_69d6, 0x4f68_3b39_45a8_8650),
                (u64::MAX, 0x283d_97ba_9728_8847, 0x763b_3f74_c45a_ff1b),
            ],
        ),
        (
            mixed,
            43,
            [
                (0, 0xeb1a_ef19_d557_0ce1, 0x910f_d4d7_8f48_eaf2),
                (77, 0xac1f_8dec_64c4_5f05, 0x2197_1000_fdec_dba1),
                (u64::MAX, 0xe1cd_8afa_f137_f3e4, 0x937e_0ab7_0b69_fdd4),
            ],
        ),
    ];
    for (seed, helpers, answers) in known {
        assert_eq!(Plan::new(&seed).helpers.len(), helpers);
        let mut round = Round::new(&seed);
        for (input, low, high) in answers {
            assert_eq!(round.run(input), (low, high), "{input}");
        }
    }
    // The seed of all zeros is a state the recipe cannot start from: it
    // is taken as the state with a one in it.
    let mut one = [0; 32];
    one[0] = 1;
    assert_eq!(Round::new(&one).run(77), Round::new(&[0; 32]).run(77));
}

#[test]
fn a_run_keeps_nothing_of_the_run_before() {
    let seed = [5; 32];
    let mut one = Round::new(&seed);
    let first = one.run(1);
    let second = one.run(2);
    assert_ne!(first, second);
    // The same two, the other way round, and each on a new page.
    assert_eq!(one.run(1), first);
    assert_eq!(Round::new(&seed).run(2), second);
    assert_ne!(Round::new(&[6; 32]).run(1), first);
}

#[test]
fn work_meets_an_effort_by_the_zero_bits_its_digest_begins_with() {
    assert!(meets(&[0xff; 32], 0));
    assert!(!meets(&[0xff; 32], 1));
    assert!(meets(&[0; 32], 256));
    assert!(!meets(&[0; 32], 257));
    for bit in 0..256usize {
        // The first one at this bit: alone, and with every bit after it.
        let mut alone = [0u8; 32];
        alone[bit / 8] = 0x80 >> (bit % 8);
        let mut full = [0xffu8; 32];
        full[..bit / 8].fill(0);
        full[bit / 8] = 0xff >> (bit % 8);
        for digest in [alone, full] {
            for effort in 0..=bit as u32 {
                assert!(meets(&digest, effort), "{bit} {effort}");
            }
            assert!(!meets(&digest, bit as u32 + 1), "{bit}");
            assert!(!meets(&digest, 300), "{bit}");
        }
    }
}

/// The try of the number 0 and of the number 3, from the start value of
/// 32 sevens for a line whose digest is 32 nines.
const TRY_0: [u8; 32] = [
    0x68, 0x79, 0xa5, 0xc6, 0x90, 0xc6, 0x04, 0x81, 0x78, 0x36, 0x2c, 0xb3, 0x6a, 0xc8, 0x1e, 0x16,
    0x2d, 0x46, 0xbd, 0xd2, 0xb7, 0x08, 0x6d, 0x07, 0x98, 0x68, 0x44, 0x10, 0x1b, 0xa9, 0x58, 0xc2,
];
const TRY_3: [u8; 32] = [
    0x03, 0xab, 0x05, 0xf7, 0x6e, 0xfa, 0x0e, 0x9b, 0xeb, 0x83, 0xd4, 0x0f, 0xa1, 0x7a, 0x99, 0x1b,
    0x4b, 0x27, 0x77, 0x6b, 0xba, 0xfa, 0x15, 0xf5, 0x31, 0xe3, 0xc6, 0xee, 0x7c, 0x39, 0x76, 0x87,
];

/// A WHOLE TRY, WORKED APART FROM THIS CRATE: the seed, what the function
/// is given and the try's digest by another SHA-256 over the labels'
/// texts and the bytes as `chat_core::work` says them, and the function
/// by the code it was taken from. For the numbers 0 to 39: two digests,
/// and of every one the zero bits it begins with.
#[test]
fn a_try_is_the_digest_worked_apart_from_this_code() {
    let (start, of) = ([7u8; 32], [9u8; 32]);
    let mut work = Work::new(&start);
    assert_eq!(work.digest(&of, 0), TRY_0);
    assert_eq!(work.digest(&of, 3), TRY_3);
    let zeros: [u32; 40] = [
        1, 0, 1, 6, 0, 0, 4, 0, 2, 0, 0, 0, 0, 2, 0, 1, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 2,
        1, 1, 0, 0, 0, 1, 0, 0, 1, 0,
    ];
    for (nonce, zeros) in zeros.into_iter().enumerate() {
        let digest = work.digest(&of, nonce as u64);
        assert!(meets(&digest, zeros) && !meets(&digest, zeros + 1), "{nonce}");
    }
    // So the first work of an effort, from a number on:
    assert_eq!(work.find(&of, 1, 0, 40), Some(0));
    assert_eq!(work.find(&of, 4, 0, 40), Some(3));
    assert_eq!(work.find(&of, 4, 4, 40), Some(6));
    assert_eq!(work.find(&of, 3, 7, 33), Some(22));
    assert_eq!(work.find(&of, 7, 0, 40), None);
    // No more tries than were allowed, and none below the first.
    assert_eq!(work.find(&of, 4, 0, 3), None);
    assert_eq!(work.find(&of, 4, 0, 4), Some(3));
    assert_eq!(work.find(&of, 0, 0, 0), None);
    assert_eq!(work.find(&of, 0, u64::MAX, 5), Some(u64::MAX));
    assert!(work.holds(&of, 3, 6));
    assert!(!work.holds(&of, 3, 7));
    assert!(!work.holds(&of, 4, 1));
}

/// The number that is work of six bits for one line from one start is
/// another try for another line, from another start, or as another
/// number: what is hashed to is another. (Whether that is work too is
/// one chance in 64 each, and nothing a test holds.)
#[test]
fn work_found_for_one_line_from_one_start_is_another_try_for_any_other() {
    let (start, of) = ([7u8; 32], [9u8; 32]);
    let found = Work::new(&start).digest(&of, 3);
    assert!(meets(&found, 6));
    let (mut other_line, mut other_start) = (of, start);
    other_line[31] ^= 1;
    other_start[0] ^= 1;
    let others = [
        Work::new(&start).digest(&other_line, 3),
        Work::new(&other_start).digest(&of, 3),
        Work::new(&start).digest(&of, 4),
    ];
    for (n, other) in others.into_iter().enumerate() {
        assert_ne!(other, found, "{n}");
    }
}
