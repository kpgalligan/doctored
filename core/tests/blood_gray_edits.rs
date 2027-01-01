//! A Grayscale document's profile and depth edits and its one-channel export, in `blood/` against the Rust they replaced
//! (`common/gray_profile_oracle.rs`, `common/gray_export_oracle.rs`): every refusal, every depth change, the plans over any sizes, and every
//! code of the neutral grid, with the checks a job counts.

use doctored_core::blood::probe_tiff as live;

use crate::gray_export_oracle as old_export;
use crate::gray_profile_oracle::{self as old, GrayDepth, GrayOp};
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::Random;

const DEPTHS: [(GrayDepth, u32); 3] = [
    (GrayDepth::Eight, 8),
    (GrayDepth::Sixteen, 16),
    (GrayDepth::ThirtyTwo, 32),
];

#[test]
fn every_edit_is_refused_or_done_the_same() {
    let mut ops = vec![(GrayOp::Assign, 0), (GrayOp::Convert, 1)];
    ops.extend(DEPTHS.map(|(depth, bits)| (GrayOp::Depth(depth), bits)));
    for (op, number) in ops {
        let name = op.menu_name();
        let want = [
            format!("{name} needs a Gray profile or space"),
            format!("{name} requires a Grayscale document"),
        ];
        assert_eq!(live::gray_op_refusals(number), want);
        for (from, bits) in DEPTHS {
            let want = old::duotone_refusal(op, from).map(String::from);
            assert_eq!(live::gray_duotone(number, bits), want, "{op:?} from {bits}");
            if let GrayOp::Depth(to) = op {
                assert_eq!(
                    live::gray_depth_step(bits, number),
                    old::depth_step(from, to)
                );
            }
        }
    }
    for name in [
        "sRGB IEC61966-2.1",
        "",
        "é“日本”\u{0}",
        &"long ".repeat(4000),
    ] {
        for (cmyk, kind) in [(false, "an RGB"), (true, "a CMYK")] {
            assert_eq!(
                live::gray_foreign(name, cmyk),
                old::non_gray_refusal(name, kind)
            );
        }
    }
    for format in [
        "png", "jpeg", "tiff", "bmp", "gif", "webp", "heic", "avif", "jxl", "exr", "hdr", "PNG", "",
    ] {
        assert_eq!(
            live::gray_export_refusal(format),
            old_export::refusal(format)
        );
    }
}

#[test]
fn the_plans_are_the_same_over_any_sizes() {
    let mut r = Random(4180);
    let edges = [
        0,
        1,
        u64::MAX,
        u64::MAX / 8,
        u64::MAX / 8 + 1,
        u64::MAX / 2,
        u64::MAX / 2 + 1,
        u64::MAX / 41,
        u64::MAX / 41 + 1,
        u64::MAX / 82,
        u64::MAX / 82 + 1,
        100_000_000,
    ];
    let any = |r: &mut Random| match r.below(3) {
        0 => edges[r.below(edges.len())],
        1 => r.next() >> r.below(64),
        _ => r.below(200_000_000) as u64,
    };
    let mut none = 0;
    for _ in 0..1_000_000 {
        let (a, b, c) = (any(&mut r), any(&mut r), any(&mut r));
        let terms = live::gray_eight_terms(a, b);
        assert_eq!(terms, old::eight_terms(a, b), "{a} {b}");
        none += usize::from(terms.is_none());
        let float = r.below(2) == 0;
        assert_eq!(
            live::gray_plan_bytes(a, b, float, c),
            old::plan_bytes(a, b, float, c),
            "{a} {b} {c}"
        );
    }
    assert!(none > 100_000, "{none}");
    for pixels in [0, 1, 99_999_999, 100_000_000] {
        assert_eq!(live::gray_export_bytes(pixels), pixels * 4);
    }
}

#[test]
fn every_code_lands_on_the_grid_the_same() {
    let codes: Vec<u16> = (0..=u16::MAX).collect();
    let want: Vec<u16> = codes.iter().map(|&v| old::eight(v)).collect();
    assert_eq!(live::on_eight_grid(&codes), want);
    let run: Vec<[u16; 4]> = codes
        .iter()
        .map(|&v| [v, v ^ 1, !v, v.rotate_left(7)])
        .collect();
    for eight in [false, true] {
        let want: Vec<[u16; 4]> = run.iter().map(|&p| old::neutral(p, eight)).collect();
        assert_eq!(live::gray_neutral(&run, eight), want);
    }
    for alpha in [false, true] {
        assert_eq!(
            live::gray_samples16(&run, alpha),
            old_export::samples16(&run, alpha)
        );
    }
    assert_eq!(live::gray_samples16(&[], true), Vec::<u16>::new());
}

#[test]
fn an_8_bit_composites_gray_is_the_same_with_the_same_checks() {
    let mut r = Random(4181);
    for count in [0, 1, 4095, 4096, 4097, 8192, 8193, 20_000] {
        let rgba: Vec<[u8; 4]> = (0..count)
            .map(|_| (r.next() as u32).to_le_bytes())
            .collect();
        let rgb: Vec<[u8; 3]> = rgba.iter().map(|p| [p[0], p[1], p[2]]).collect();
        for refuse_at in 0..7 {
            for alpha in [false, true] {
                let job = Job::refusing(refuse_at);
                let want = old_export::samples8(&rgba, alpha, JobContext::new(&job));
                let (got, control) = controlled(refuse_at, |control| {
                    live::gray_samples8(rgba.as_flattened(), 4, alpha, control)
                });
                assert_eq!(got, want, "{count} at {refuse_at}");
                same_job(&control, &job, "rgba");
            }
            let job = Job::refusing(refuse_at);
            let want = old_export::samples8(&rgb, false, JobContext::new(&job));
            let (got, control) = controlled(refuse_at, |control| {
                live::gray_samples8(rgb.as_flattened(), 3, false, control)
            });
            assert_eq!(got, want, "{count} at {refuse_at}");
            same_job(&control, &job, "rgb");
        }
    }
}
