//! A RAW local mask's blob (`blood/raw_local_mask.blood`) against the Rust it replaced: what each is found to be, byte coverage, an edit that changes
//! nothing and an exact remap, each under a job that stops at every checkpoint.

use std::sync::Arc;

use doctored_core::blood::probe_small_files as live;
use doctored_core::job_control::DrJobControl;
use doctored_core::raw_local_mask::RawLocalMask;

use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::Random;
use crate::raw_local_mask_oracle as old;

const LIMIT: u64 = 1 << 40;

#[test]
fn a_blob_is_found_to_be_what_it_was() {
    let mut r = Random(4191);
    let mut read = 0;
    let mut same = |bytes: &[u8]| {
        let want = [
            old::header_dimensions(bytes).map(Some),
            old::validate_blob(bytes).map(Some),
            old::validate_stored_blob(bytes),
        ];
        read += usize::from(want[1].is_ok());
        assert_eq!(
            live::mask_checked(bytes),
            want,
            "{:?}",
            &bytes[..bytes.len().min(20)]
        );
    };
    for _ in 0..3_000 {
        let size = [1 + r.below(5) as u32, 1 + r.below(5) as u32];
        let mut blob = old::empty_bytes(size[0], size[1]).unwrap();
        for at in 0..=blob.len() {
            same(&blob[..at]);
        }
        for at in 0..16 {
            for value in [0, 1, 2, 255, r.next() as u8] {
                let was = std::mem::replace(&mut blob[at], value);
                same(&blob);
                blob[at] = was;
            }
        }
        blob.push(0);
        same(&blob);
    }
    let edges = [
        0,
        1,
        2,
        7_999,
        8_000,
        8_001,
        10_000,
        10_001,
        64_000_000,
        64_000_001,
        100_000_000,
        u32::MAX,
    ];
    for w in edges {
        for h in edges {
            assert_eq!(
                live::mask_dimensions(w, h),
                old::dimensions(w, h),
                "{w} {h}"
            );
            let words = [1u32, w, h].map(u32::to_le_bytes).concat();
            same(&[b"RZLM", &words[..]].concat());
        }
    }
    assert!(read > 5_000, "{read}");
}

/// `live` under a control stopped at each checkpoint against `want` under a job stopped there.
fn same_at_every_stop(
    case: &str,
    stops: &[u64],
    live: impl Fn(&DrJobControl) -> Result<Option<Vec<u8>>, String> + Sync,
    want: impl Fn(JobContext<'_>) -> Result<Option<Vec<u8>>, String>,
) {
    for &stop in stops {
        let job = Job::refusing(stop);
        let want = want(JobContext::new(&job));
        let (got, control) = controlled(stop, &live);
        assert!(
            got == want,
            "{case} at {stop}: {:?} {:?}",
            got.as_ref().err(),
            want.as_ref().err()
        );
        same_job(&control, &job, &format!("{case} at {stop}"));
    }
}

fn encoded(mask: Option<RawLocalMask>) -> Option<Vec<u8>> {
    mask.map(|mask| mask.encoded().to_vec())
}

#[test]
fn byte_coverage_widens_as_it_did() {
    let mut r = Random(4192);
    for (w, h) in [
        (1, 1),
        (3, 5),
        (256, 256),
        (257, 256),
        (300, 700),
        (65_536, 2),
        (65_537, 2),
    ] {
        for kind in 0..3 {
            let n = (w * h) as usize;
            let mut samples: Vec<u8> = (0..n)
                .map(|_| if kind == 0 { r.next() as u8 } else { 0 })
                .collect();
            if kind == 1 {
                samples[n - 1] = 1;
            }
            same_at_every_stop(
                &format!("{w} x {h} {kind}"),
                &[0, 1, 2, 3, 4, 5],
                |control| {
                    RawLocalMask::from_coverage(&samples, w, h, LIMIT, 0, Some(control))
                        .map(encoded)
                },
                |job| {
                    job.report(0.0, 1)?;
                    job.check()?;
                    job.reserve(0)?;
                    let made = old::from_coverage(&samples, w, h, job)?;
                    job.report(1.0, 5)?;
                    Ok(made)
                },
            );
        }
    }
}

fn mask(r: &mut Random, w: u32, h: u32) -> RawLocalMask {
    let mut blob = old::empty_bytes(w, h).unwrap();
    blob[16..].fill_with(|| r.next() as u8);
    RawLocalMask::from_blob(Arc::new(blob)).unwrap()
}

#[test]
fn an_edit_that_changes_nothing_is_none() {
    let mut r = Random(4193);
    for (w, h) in [(4, 3), (300, 200), (181, 181)] {
        let full = RawLocalMask::edit(None, w, h, r#"{"op":"full"}"#, LIMIT, 0, None)
            .unwrap()
            .unwrap();
        let other = mask(&mut r, w, h);
        for (prior, same) in [(&full, true), (&other, false)] {
            same_at_every_stop(
                &format!("{w} x {h} {same}"),
                &[
                    0,
                    1,
                    4,
                    3 * u64::from(h) + 4,
                    3 * u64::from(h) + 5,
                    3 * u64::from(h) + 6,
                ],
                |control| {
                    RawLocalMask::edit(
                        Some(prior),
                        w,
                        h,
                        r#"{"op":"full"}"#,
                        LIMIT,
                        0,
                        Some(control),
                    )
                    .map(encoded)
                },
                |job| {
                    job.report(0.0, 1)?;
                    job.check()?;
                    job.reserve(0)?;
                    job.reserve(0)?;
                    // The full field's own rows.
                    for y in 0..h {
                        job.check()?;
                        for x in 0..w {
                            job.every(x as usize)?;
                        }
                        job.report(f64::from(y + 1) / f64::from(h) * 0.9, 3)?;
                    }
                    for _ in full.encoded().chunks(65536) {
                        job.check()?;
                    }
                    job.report(1.0, 5)?;
                    Ok((!same).then(|| full.encoded().to_vec()))
                },
            );
        }
        // One bit apart, wherever it is.
        for at in [16, full.encoded().len() / 2, full.encoded().len() - 1] {
            let mut blob = full.encoded().to_vec();
            blob[at] ^= 1;
            let near = RawLocalMask::from_blob(Arc::new(blob)).unwrap();
            let made =
                RawLocalMask::edit(Some(&near), w, h, r#"{"op":"full"}"#, LIMIT, 0, None).unwrap();
            assert_eq!(encoded(made).as_deref(), Some(full.encoded()));
        }
    }
}

#[test]
fn an_exact_remap_is_the_same_samples() {
    let mut r = Random(4194);
    const AXES: [[i64; 4]; 8] = [
        [1, 0, 0, 1],
        [-1, 0, 0, 1],
        [1, 0, 0, -1],
        [-1, 0, 0, -1],
        [0, 1, 1, 0],
        [0, -1, 1, 0],
        [0, 1, -1, 0],
        [0, -1, -1, 0],
    ];
    for round in 0..600 {
        let (w, h) = [(1, 1), (5, 3), (40, 7), (4097, 2), (9, 20)][r.below(5)];
        let (dw, dh) = if r.below(2) == 0 {
            (w, h)
        } else {
            (1 + r.below(50) as u32, 1 + r.below(30) as u32)
        };
        let source = mask(&mut r, w, h);
        let axes = AXES[r.below(8)];
        let shift = |r: &mut Random, n: u32| {
            [
                0,
                i64::from(n),
                r.below(9) as i64 - 4,
                1_000_000_000,
                -1_000_000_000,
            ][r.below(5).min(r.below(5))]
        };
        let map = [
            axes[0],
            axes[1],
            axes[2],
            axes[3],
            shift(&mut r, w),
            shift(&mut r, h),
        ];
        let request = format!(
            r#"{{"kind":"affine","version":1,"width":{dw},"height":{dh},"inverse":{map:?},"filter":"bilinear"}}"#
        );
        let (got, control) = controlled(0, |control| {
            source
                .remap(&request, 1, LIMIT, 0, Some(control))
                .map(encoded)
        });
        if got
            .as_ref()
            .is_err_and(|why| why.contains("corners exceed"))
        {
            continue;
        }
        let want = |job: JobContext<'_>| {
            job.report(0.0, 1)?;
            job.check()?;
            job.reserve(0)?;
            if (dw, dh) == (w, h) && map == [1, 0, 0, 1, 0, 0] {
                job.report(1.0, 5)?;
                return Ok(None);
            }
            let made = old::remap_exact(source.encoded(), map, (w, h), (dw, dh), job)?;
            job.check()?;
            job.report(1.0, 5)?;
            Ok(Some(made))
        };
        let job = Job::default();
        assert!(got == want(JobContext::new(&job)), "{request} {got:?}");
        same_job(&control, &job, &request);
        if round % 20 == 0 {
            let stops = [1, 2, 3, 4, 5, 6, 7];
            same_at_every_stop(
                &request,
                &stops,
                |control| {
                    source
                        .remap(&request, 1, LIMIT, 0, Some(control))
                        .map(encoded)
                },
                want,
            );
        }
    }
}
