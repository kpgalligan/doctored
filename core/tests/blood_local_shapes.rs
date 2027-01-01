//! The RAW local masks' commands (`blood/raw_local_coverage.blood`) against the Rust they replaced: what each is refused for and its work, the
//! samples of every shape and brush, and a Develop Filter's map, each under a job that stops at every checkpoint.

use serde_json::json;

use doctored_core::blood::probe_flat_open as live;
use doctored_core::raw_local_mask::RawLocalMask;

use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::Random;
use crate::raw_local_coverage_oracle::{self as old, Command};
use crate::raw_local_mask_oracle::empty_bytes;

const LIMIT: u64 = 1 << 40;

/// A number of a command: mostly one it admits, or an edge, or one it refuses.
fn number(r: &mut Random, most: f64) -> f64 {
    match r.below(12) {
        0 => 0.0,
        1 => most,
        2 => [-0.0, -1.0e-9, 1.0e-300, 1.0e300, 0.5][r.below(5)],
        3 => most + [1.0e-9, 1.0][r.below(2)],
        4 => (r.below(1 + most as usize)) as f64 + [0.0, 0.5][r.below(2)],
        _ => r.next() as f64 / u64::MAX as f64 * most,
    }
}

fn command(r: &mut Random, w: u32, h: u32) -> String {
    let (fw, fh, long) = (f64::from(w), f64::from(h), f64::from(w.max(h)));
    let point = |r: &mut Random| [number(r, fw), number(r, fh)];
    let radius =
        |r: &mut Random| number(r, 2.0 * long).max([1.0e-3, 0.0][usize::from(r.below(9) == 0)]);
    let value = match r.below(9) {
        0 => json!({"op":"empty"}),
        1 => json!({"op":"full"}),
        2 => json!({"op":"invert"}),
        3 | 4 => {
            let across = [radius(r), radius(r)];
            json!({"op":"radial","center":point(r),"radius":across,"hardness":number(r, 1.0)})
        }
        5 | 6 => {
            let from = point(r);
            let to = if r.below(8) == 0 { from } else { point(r) };
            json!({"op":"linear","from":from,"to":to})
        }
        _ => {
            let dabs: Vec<_> = (0..r.below(6))
                .map(|_| {
                    let across = if r.below(3) == 0 { radius(r) } else { 0.3 + number(r, long / 3.0) };
                    json!({"center":point(r),"radius":across,"hardness":number(r, 1.0),"opacity":number(r, 1.0)})
                })
                .collect();
            let mode = ["add", "subtract"][r.below(2)];
            json!({"op":"brush","mode":mode,"dabs":dabs})
        }
    };
    value.to_string()
}

#[test]
fn a_command_is_refused_and_weighed_as_it_was() {
    let mut r = Random(41_701);
    let (mut taken, mut refused) = (0, 0);
    let mut same = |text: &str, w: u32, h: u32| {
        let want = serde_json::from_str::<Command>(text)
            .map_err(|e| format!("invalid local mask command: {e}"))
            .and_then(|command| command.validate(w, h));
        *(if want.is_ok() {
            &mut taken
        } else {
            &mut refused
        }) += 1;
        assert_eq!(live::command_work(text, w, h), want, "{w}x{h} {text}");
    };
    for _ in 0..60_000 {
        let (w, h) = (1 + r.below(300) as u32, 1 + r.below(300) as u32);
        let text = command(&mut r, w, h);
        same(&text, w, h);
    }
    // The dabs and the work they may have, from both sides.
    let dab = |radius: f64| json!({"center":[4000.0,4000.0],"radius":radius,"hardness":0.5,"opacity":1.0});
    let brush =
        |dabs: Vec<serde_json::Value>| json!({"op":"brush","mode":"add","dabs":dabs}).to_string();
    for count in [4095, 4096, 4097] {
        same(&brush(vec![dab(2.0); count]), 8000, 8000);
    }
    for count in [3, 4, 5] {
        same(&brush(vec![dab(8000.0); count]), 8000, 8000);
    }
    let odd = json!({"center":[1.0,1.0],"radius":-1.0,"hardness":0.5,"opacity":1.0});
    same(
        &brush([vec![dab(8000.0); 5], vec![odd.clone()]].concat()),
        8000,
        8000,
    );
    same(
        &brush([vec![odd], vec![dab(8000.0); 5]].concat()),
        8000,
        8000,
    );
    assert!(taken > 20_000 && refused > 10_000, "{taken} {refused}");
}

/// `stops` of a run that makes `all` checkpoints: none, the first ones, the last ones and some between.
fn stops(r: &mut Random, all: u64) -> Vec<u64> {
    let some = (0..3).map(|_| 1 + r.below(all.max(1) as usize) as u64);
    [0, 1, 2, 3, all.saturating_sub(1).max(1), all.max(1)]
        .into_iter()
        .chain(some)
        .collect()
}

#[test]
fn every_command_makes_the_samples_it_made() {
    let mut r = Random(41_702);
    let (mut made, mut stopped) = (0, 0);
    for k in 0..4_000 {
        let (w, h) = match k % 40 {
            0 => (1, 1),
            1 => (4097, 2),
            2 => (130, 70),
            _ => (1 + r.below(40) as u32, 1 + r.below(40) as u32),
        };
        let text = command(&mut r, w, h);
        let Ok(parsed) = serde_json::from_str::<Command>(&text) else {
            continue;
        };
        if parsed.validate(w, h).is_err() {
            continue;
        }
        let mut prior = empty_bytes(w, h).unwrap();
        let held = r.below(4) > 0;
        for b in &mut prior[16..] {
            *b = [0, 255, r.next() as u8][r.below(3)];
        }
        let prior = held.then_some(prior);
        let mask = prior
            .as_ref()
            .map(|p| RawLocalMask::from_blob(std::sync::Arc::new(p.clone())).unwrap());
        // The edit around the command makes three checks of its own before it, so the whole is run once and then stopped inside.
        let whole = Job::refusing(0);
        let want = parsed.apply(prior.as_deref(), w, h, JobContext::new(&whole));
        let (got, control) = controlled(0, |control| {
            RawLocalMask::edit(mask.as_ref(), w, h, &text, LIMIT, 0, Some(control))
        });
        let got = got.map(|m| m.map(|m| m.encoded().to_vec()));
        let same_again = want.as_ref().ok() == prior.as_ref() && prior.is_some();
        let want = want.map(|b| (!same_again).then_some(b));
        assert!(
            got == want,
            "{w}x{h} {text}: {:?} {:?}",
            got.err(),
            want.err()
        );
        if want.is_err() {
            continue;
        }
        made += 1;
        assert!(control.checkpoints() > whole.seen.get(), "{text}");
        let before = whole.reports.borrow().len();
        let seen = control.reports();
        assert!(
            seen.windows(before.max(1)).any(|part| part
                .iter()
                .zip(whole.reports.borrow().iter())
                .all(|(a, b)| a.progress == b.progress && a.stage == b.stage))
                || before == 0,
            "{text}"
        );
        if k % 8 == 0 {
            for stop in stops(&mut r, control.checkpoints()).into_iter().skip(1) {
                let (got, _) = controlled(stop, |control| {
                    RawLocalMask::edit(mask.as_ref(), w, h, &text, LIMIT, 0, Some(control))
                });
                assert_eq!(
                    got.err().as_deref(),
                    Some("operation cancelled"),
                    "{text} at {stop}"
                );
                stopped += 1;
            }
        }
    }
    assert!(made > 1_500 && stopped > 1_000, "{made} {stopped}");
}

#[test]
fn a_map_is_read_onto_a_mask_as_it_was() {
    let mut r = Random(41_703);
    for k in 0..1_500 {
        let side = |r: &mut Random, most: usize| 1 + r.below(most) as u32;
        let (w, h) = if k % 50 == 0 {
            (4097, 3)
        } else {
            (side(&mut r, 60), side(&mut r, 60))
        };
        let (mw, mh) = (side(&mut r, 24), side(&mut r, 24));
        let samples: Vec<u8> = (0..mw * mh)
            .map(|_| [0, 255, 127, 128, r.next() as u8][r.below(5)])
            .collect();
        let whole = Job::refusing(0);
        let all = old::map_coverage((w, h), (mw, mh), &samples, JobContext::new(&whole));
        assert!(all.is_ok());
        for stop in stops(&mut r, whole.seen.get()) {
            let job = Job::refusing(stop);
            let want = old::map_coverage((w, h), (mw, mh), &samples, JobContext::new(&job));
            let (got, control) = controlled(stop, |control| {
                live::map_coverage((w, h), (mw, mh), &samples, control)
            });
            assert!(got == want, "{w}x{h} of {mw}x{mh} at {stop}");
            same_job(&control, &job, &format!("{w}x{h} of {mw}x{mh} at {stop}"));
        }
    }
}
