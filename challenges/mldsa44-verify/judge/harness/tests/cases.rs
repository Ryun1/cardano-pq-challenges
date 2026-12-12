//! The cases: deterministic in the seed, the class counts and order, every
//! message 32 bytes, every expectation agreed by both oracles (the crate and
//! the FIPS 204 module), twins one bit from their parent, the traps accepted
//! by the wrong verifier they trap, and the differential set's composition.
use harness::cases::{
    self, differential, pk_regions, regions, twin_sources, verify_cases, workload, workload_pairs,
    MlDsaCase, CLASSES, DIFFERENTIAL, DIFF_SIGS, DIFF_SIG_FLIPS, MSG_FLIPS, WORKLOAD_CASES,
    WORKLOAD_INVALID,
};
use harness::mldsa::fips::{self, Lax};
use harness::mldsa::{
    prehash_sha512_m_prime, verify, verify_ctx, verify_fips, verify_internal, MSG_LEN, PK_LEN,
    SIG_LEN,
};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const SEEDS: [u64; 3] = [1, 2, 0xdead_beef];

fn diff1() -> &'static [MlDsaCase] {
    static D: OnceLock<Vec<MlDsaCase>> = OnceLock::new();
    D.get_or_init(|| differential(1))
}

/// The classes in order of first appearance, each with its count; panics if
/// a class's cases are not contiguous.
fn class_counts(cases: &[MlDsaCase]) -> Vec<(&'static str, usize)> {
    let mut out: Vec<(&'static str, usize)> = Vec::new();
    for c in cases {
        match out.last_mut() {
            Some((k, n)) if *k == c.class => *n += 1,
            _ => {
                assert!(
                    out.iter().all(|(k, _)| *k != c.class),
                    "{} is split",
                    c.class
                );
                out.push((c.class, 1));
            }
        }
    }
    out
}

fn by_class(cases: &[MlDsaCase]) -> BTreeMap<&'static str, Vec<&MlDsaCase>> {
    let mut m: BTreeMap<&'static str, Vec<&MlDsaCase>> = BTreeMap::new();
    for c in cases {
        m.entry(c.class).or_default().push(c);
    }
    m
}

/// The bits in which a and b differ, as (field, byte, mask); fields must
/// have equal lengths.
fn diff_bits(a: &MlDsaCase, b: &MlDsaCase) -> Vec<(&'static str, usize, u8)> {
    let mut out = Vec::new();
    for (f, x, y) in [
        ("pk", &a.pk, &b.pk),
        ("msg", &a.msg, &b.msg),
        ("sig", &a.sig, &b.sig),
    ] {
        assert_eq!(x.len(), y.len());
        for (i, (p, q)) in x.iter().zip(y.iter()).enumerate() {
            if p != q {
                out.push((f, i, p ^ q));
            }
        }
    }
    out
}

/// The single flipped bit between a parent and its twin: (field, byte).
fn one_bit(parent: &MlDsaCase, twin: &MlDsaCase) -> (&'static str, usize) {
    let d = diff_bits(parent, twin);
    assert!(
        d.len() == 1 && d[0].2.count_ones() == 1,
        "{}: not one bit from its parent: {d:?}",
        twin.what
    );
    (d[0].0, d[0].1)
}

fn assert_lengths(cases: &[MlDsaCase]) {
    for c in cases {
        assert_eq!(
            (c.pk.len(), c.msg.len(), c.sig.len()),
            (PK_LEN, MSG_LEN, SIG_LEN),
            "{} {}",
            c.class,
            c.what
        );
    }
}

/// Both oracles give every case its expectation (the FIPS 204 module on all
/// cores: it is the slow one).
fn assert_oracles(cases: &[MlDsaCase]) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = cases.len().div_ceil(threads);
    std::thread::scope(|s| {
        for part in cases.chunks(chunk) {
            s.spawn(move || {
                for c in part {
                    assert_eq!(
                        verify(&c.pk, &c.msg, &c.sig),
                        c.expect,
                        "crate on {} {}",
                        c.class,
                        c.what
                    );
                    assert_eq!(
                        verify_fips(&c.pk, &c.msg, &c.sig),
                        c.expect,
                        "FIPS 204 module on {} {}",
                        c.class,
                        c.what
                    );
                }
            });
        }
    });
}

#[test]
fn verify_cases_are_deterministic_and_counted() {
    for seed in SEEDS {
        let v = verify_cases(seed);
        assert_eq!(v, verify_cases(seed), "seed {seed}");
        assert_eq!(class_counts(&v), CLASSES.to_vec(), "seed {seed}");
        assert_lengths(&v);
        assert_oracles(&v);
        let valid = v.iter().filter(|c| c.expect).count();
        assert_eq!(
            valid,
            10 + 16 + 5,
            "official, salted and edge are the valid ones"
        );
    }
    assert_ne!(verify_cases(1)[15..], verify_cases(2)[15..]);
}

#[test]
fn workload_is_32_byte_twinned_and_never_repeats() {
    for seed in SEEDS {
        let pairs = workload_pairs(seed);
        let w = workload(seed);
        assert_eq!(w, workload(seed));
        assert_eq!(w.len(), WORKLOAD_CASES);
        assert_lengths(&w);
        for (i, (c, (v, t))) in w.iter().zip(&pairs).enumerate() {
            assert!(v.expect);
            match t {
                Some(t) => {
                    assert!(!t.expect && c == t, "case {i}");
                    assert_eq!(one_bit(v, t).0, "sig");
                }
                None => assert!(c == v && c.expect, "case {i}"),
            }
        }
        assert_eq!(w.iter().filter(|c| !c.expect).count(), WORKLOAD_INVALID);
        // The twins' positions follow no pattern a verify could count on.
        let at: Vec<usize> = (0..w.len()).filter(|&i| !w[i].expect).collect();
        assert!(
            (0..4).all(|r| at.iter().filter(|&&i| i % 4 == r).count() > 32),
            "seed {seed}: {at:?}"
        );
        assert!(at[0] < 64 && *at.last().unwrap() > w.len() - 64, "{at:?}");
        // Every key, message and signature is the workload's only one.
        for (what, f) in [
            (
                "pk",
                (|c: &MlDsaCase| c.pk.clone()) as fn(&MlDsaCase) -> Vec<u8>,
            ),
            ("msg", |c| c.msg.clone()),
            ("sig", |c| c.sig.clone()),
        ] {
            let distinct: std::collections::HashSet<Vec<u8>> = w.iter().map(f).collect();
            assert_eq!(distinct.len(), w.len(), "seed {seed}: a repeated {what}");
        }
    }
    assert_ne!(workload(1), workload(2));
    let twins = |s| workload(s).iter().map(|c| c.expect).collect::<Vec<_>>();
    assert_ne!(
        twins(1),
        twins(2),
        "the twins' positions depend on the seed"
    );
    assert_oracles(&workload(1));
}

#[test]
fn mutation_twins_are_one_bit_from_their_parents() {
    for seed in SEEDS {
        let v = verify_cases(seed);
        let m = &by_class(&v)["mutation"];
        let src = twin_sources(seed);
        assert_eq!(m.len(), src.len() + MSG_FLIPS.len());
        for (i, (t, p)) in m.iter().zip(&src).enumerate() {
            let (field, at) = one_bit(p, t);
            assert_eq!(field, "sig");
            if i < 13 {
                assert!(regions(&p.sig)[i].1.contains(&at), "twin {i} region");
            }
        }
        // The message flips are on salted[0], one in each range of MSG_FLIPS.
        let s0 = by_class(&v)["salted"][0];
        for (t, (_, range)) in m[src.len()..].iter().zip(MSG_FLIPS) {
            let (field, at) = one_bit(s0, t);
            assert_eq!(field, "msg");
            assert!(range.contains(&at), "{}", t.what);
        }
        // The traps change one byte of salted[0]'s key: ρ at 0, 31 and inside,
        // then one byte of each t1 polynomial.
        let traps = &by_class(&v)["trap"];
        let at: Vec<usize> = traps
            .iter()
            .map(|t| {
                let d = diff_bits(s0, t);
                assert!(d.len() == 1 && d[0].0 == "pk", "{}", t.what);
                d[0].1
            })
            .collect();
        assert_eq!((at[0], at[1]), (0, 31));
        assert!((1..31).contains(&at[2]));
        for p in 0..4 {
            assert!(pk_regions()[p + 1].1.contains(&at[3 + p]));
        }
    }
}

/// Each invalid trap is accepted by the wrong verifier it is there to catch,
/// so it is a trap and not just a broken signature.
#[test]
fn traps_are_accepted_by_the_verifier_they_trap() {
    let lax = |pk: &[u8], msg: &[u8], sig: &[u8], l: Lax| fips::verify(pk, msg, &[], sig, l);
    let hint = Lax {
        hint: true,
        ..Lax::default()
    };
    let no_norm = Lax {
        no_norm: true,
        ..Lax::default()
    };
    let prefix = |k| Lax {
        prefix: Some(k),
        ..Lax::default()
    };
    let mu_true = |pk: &[u8], msg: &[u8]| fips::mu_of(&fips::shake256(&[pk], 64), &[&[0, 0], msg]);
    let foreign_ok = |c: &MlDsaCase, what: &str| -> bool {
        let (pk, msg, sig) = (&c.pk[..], &c.msg[..], &c.sig[..]);
        match what {
            "context" => verify_ctx(pk, msg, &[0x01], sig),
            "prehash" => verify_internal(pk, &prehash_sha512_m_prime(msg), sig),
            "internal" => verify_internal(pk, msg, sig),
            "m_prime_00" => verify_internal(pk, &[&[0][..], msg].concat(), sig),
            "m_prime_after" => verify_internal(pk, &[msg, &[0, 0]].concat(), sig),
            "tr_32" => {
                let tr = fips::shake256(&[pk], 64);
                fips::verify_mu(
                    pk,
                    &fips::mu_of(&tr[..32], &[&[0, 0], msg]),
                    sig,
                    Lax::default(),
                )
            }
            "mu_no_tr" => fips::verify_mu(
                pk,
                &fips::shake256(&[&[0, 0], msg], 64),
                sig,
                Lax::default(),
            ),
            "mu_32" => fips::verify_mu(pk, &mu_true(pk, msg)[..32], sig, Lax::default()),
            w => panic!("unknown foreign case {w}"),
        }
    };
    for seed in SEEDS {
        let v = verify_cases(seed);
        let m = by_class(&v);
        let salted = &m["salted"];
        for c in &m["foreign"] {
            if c.what == "wrong_key" {
                assert!(verify(&salted[1].pk, &c.msg, &c.sig));
            } else {
                assert!(foreign_ok(c, &c.what), "foreign {}", c.what);
            }
        }
        for c in &m["norm"] {
            assert!(lax(&c.pk, &c.msg, &c.sig, no_norm), "norm {}", c.what);
        }
        for c in &m["hint"] {
            assert!(lax(&c.pk, &c.msg, &c.sig, hint), "hint {}", c.what);
        }
        for (k, c) in m["ctilde"].iter().enumerate() {
            assert!(
                lax(&c.pk, &c.msg, &c.sig, prefix(k + 1)),
                "ctilde {}",
                c.what
            );
            assert!(
                !lax(&c.pk, &c.msg, &c.sig, prefix(k + 2)),
                "ctilde {}",
                c.what
            );
        }
    }
    // The differential's traps likewise (its contexts are drawn, so not those).
    let d = by_class(diff1());
    for c in &d["foreign"] {
        let what = c.what.rsplit(' ').next().unwrap();
        if what != "context" && what != "wrong_key" {
            assert!(foreign_ok(c, what), "differential foreign {}", c.what);
        }
    }
    for c in d["norm"].iter().filter(|c| !c.expect) {
        assert!(lax(&c.pk, &c.msg, &c.sig, no_norm), "{}", c.what);
    }
    for c in &d["ctilde"] {
        assert!(lax(&c.pk, &c.msg, &c.sig, prefix(1)), "{}", c.what);
    }
    for c in &d["hint"] {
        let lax_reads_same = [
            "unordered_first",
            "unordered_last",
            "repeat",
            "tail_first",
            "tail_last",
        ]
        .iter()
        .any(|k| c.what.ends_with(k));
        if lax_reads_same {
            assert!(lax(&c.pk, &c.msg, &c.sig, hint), "{}", c.what);
        }
    }
}

#[test]
fn differential_is_deterministic() {
    assert_eq!(diff1(), &differential(1)[..]);
    let other = differential(2);
    assert_eq!(class_counts(&other), DIFFERENTIAL.to_vec());
    assert_ne!(diff1()[15..], other[15..]);
}

#[test]
fn differential_composition() {
    let d = diff1();
    assert_eq!(class_counts(d), DIFFERENTIAL.to_vec());
    assert!(d.len() >= 10_000);
    assert_lengths(d);
    let m = by_class(d);
    let valid = &m["valid"];
    assert!(valid.iter().all(|c| c.expect));
    let keys: std::collections::BTreeSet<&Vec<u8>> = valid.iter().map(|c| &c.pk).collect();
    assert_eq!(keys.len(), cases::DIFF_KEYS);

    // sig_flip: one bit of valid[j], in region (5j + t) mod 13; every region.
    let mut per_region = [0usize; 13];
    for (k, t) in m["sig_flip"].iter().enumerate() {
        let (j, r) = (k / DIFF_SIG_FLIPS, k % 13);
        let p = valid[j];
        let (field, at) = one_bit(p, t);
        assert_eq!(field, "sig");
        assert!(regions(&p.sig)[r].1.contains(&at), "{}", t.what);
        per_region[r] += 1;
    }
    assert!(per_region
        .iter()
        .all(|&n| n >= DIFF_SIGS * DIFF_SIG_FLIPS / 13));

    // pk_flip: one bit of the key in region j mod 5 (ρ, t1_0..t1_3).
    for (j, t) in m["pk_flip"].iter().enumerate() {
        let (field, at) = one_bit(valid[j], t);
        assert_eq!(field, "pk");
        assert!(pk_regions()[j % 5].1.contains(&at), "{}", t.what);
    }

    // msg_flip: one bit of message byte j mod 32: every byte 32 times.
    for (j, t) in m["msg_flip"].iter().enumerate() {
        assert_eq!(one_bit(valid[j], t), ("msg", j % MSG_LEN));
    }

    // hint: only the hint section of valid[j] changes; all seven kinds occur.
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for (j, t) in m["hint"].iter().enumerate() {
        let d = diff_bits(valid[j], t);
        assert!(!d.is_empty() && d.iter().all(|(f, at, _)| *f == "sig" && *at >= 2336));
        *kinds
            .entry(t.what.rsplit(' ').next().unwrap().into())
            .or_default() += 1;
    }
    assert_eq!(kinds.len(), 7, "{kinds:?}");
    assert!(kinds.values().all(|&n| n >= 100), "{kinds:?}");

    // foreign: 32 of each of the nine kinds.
    let mut f: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &m["foreign"] {
        *f.entry(c.what.rsplit(' ').next().unwrap()).or_default() += 1;
    }
    assert_eq!(f.len(), 9);
    assert!(f.values().all(|&n| n == 32), "{f:?}");

    // norm: ‖z‖∞ in the band each case names; near ones valid, the rest not.
    let zb = fips::GAMMA1 - fips::BETA;
    for c in &m["norm"] {
        let z = fips::z_decode(&c.sig[32..32 + fips::Z_LEN]);
        let zmax = z.iter().flatten().map(|x| x.abs()).max().unwrap();
        let band = match c.what.rsplit(' ').next().unwrap() {
            "near" => zb - 16..=zb - 1,
            "over" => zb..=zb + 15,
            "far" => fips::GAMMA1 - 8..=fips::GAMMA1,
            w => panic!("{w}"),
        };
        assert!(band.contains(&zmax), "{} {zmax}", c.what);
        assert_eq!(c.expect, c.what.ends_with("near"));
    }

    // edge: a hinted coefficient where Decompose wraps.
    for c in &m["edge"] {
        assert!(fips::wrap_hinted_coefs(&c.pk, &c.sig) > 0, "{}", c.what);
    }
    let invalid = d.iter().filter(|c| !c.expect).count();
    assert_eq!(d.len() - invalid, 10 + DIFF_SIGS + 128 + 64);
}

#[test]
fn differential_both_oracles() {
    assert_oracles(diff1());
}
