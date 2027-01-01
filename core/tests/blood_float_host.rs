//! Float interchange's samples (`blood/float_io.blood`) and a host's pixels (`blood/host_pixels.blood`) against the Rust they replaced
//! (`common/float_io_oracle.rs`, `common/host_pixels_oracle.rs`): every form of a stored float source over every kind of number, the
//! exports' samples, every layout in every orientation with every code of its depth, padded rows, and the plans and refusals.

use doctored_core::blood::probe_modes as live;
use doctored_core::hdr_transfer::HdrTransfer;

use crate::float_io_oracle::{self as old_float, FloatContainer, Source};
use crate::host_pixels_oracle as old;
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::{bit, Random};

fn pick<T: Copy>(r: &mut Random, from: &[T]) -> T {
    from[r.below(from.len())]
}

fn bits(pixels: &[[f32; 4]]) -> Vec<[u32; 4]> {
    pixels.iter().map(|p| p.map(bit)).collect()
}

/// A number a float file may hold: in range, past it, tiny, or none.
fn light(r: &mut Random) -> f32 {
    match r.below(4) {
        0 => r.component(),
        1 => (r.unit() - 0.5) * 300_000.0,
        2 => f32::from_bits(r.next() as u32),
        _ => r.unit() * 4.0,
    }
}

const MATRICES: [[[f64; 3]; 3]; 3] = [
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    [
        [1.6605, -0.5876, -0.0728],
        [-0.1246, 1.1329, -0.0083],
        [-0.0182, -0.1006, 1.1187],
    ],
    [[-3.0, 2.0, 1e6], [0.0, -0.0, 0.0], [1e-30, 1e30, -1e30]],
];

#[test]
fn stored_floats_become_the_same_pixels_with_the_same_checks() {
    let mut r = Random(4220);
    let mut bounded = 0;
    for round in 0..3000 {
        let (w, h) = match round % 60 {
            0 => (4097, 2),
            1 => (2, 4100),
            _ => (1 + r.below(9) as u32, 1 + r.below(9) as u32),
        };
        for channels in 1..=4 {
            let source = Source {
                size: (w, h),
                orientation: r.below(9) as u8,
                channels,
                alpha: pick(&mut r, &[None, Some(false), Some(true), Some(true)]),
                samples: (0..(w * h) as usize * channels)
                    .map(|_| light(&mut r))
                    .collect(),
                matrix: pick(&mut r, &[None, Some(0), Some(1), Some(2)])
                    .map(|m: usize| MATRICES[m]),
            };
            let refuse_at = if round % 5 == 0 {
                1 + r.below(3) as u64
            } else {
                0
            };
            let job = Job::refusing(refuse_at);
            let want = old_float::rows(&source, JobContext::new(&job));
            let turned = (5..=8).contains(&source.orientation);
            let upright = if turned { (h, w) } else { (w, h) };
            let stored = live::float_stored(
                (w, h),
                channels,
                source.orientation,
                source.alpha == Some(true),
                source.matrix,
            );
            let (got, control) = controlled(refuse_at, |control| {
                let upright = (upright.0 as usize, upright.1 as usize);
                live::float_rows(&source.samples, stored, upright, control)
            });
            let told = |answer: Result<(Vec<[f32; 4]>, u64), String>| {
                answer.map(|(pixels, clamped)| (bits(&pixels), clamped))
            };
            bounded += want.as_ref().map_or(0, |w| w.1);
            assert!(told(got) == told(want), "{source:?}");
            same_job(&control, &job, "rows");
        }
    }
    assert!(bounded > 50_000, "{bounded}");
}

#[test]
fn exported_floats_are_the_same_samples_with_the_same_checks() {
    let mut r = Random(4221);
    let forms = [
        (FloatContainer::Tiff, 0),
        (FloatContainer::Exr, 1),
        (FloatContainer::Radiance, 2),
        (FloatContainer::HostStill, 0),
    ];
    for round in 0..600 {
        let alpha = |r: &mut Random| match round % 3 {
            0 => 1.0,
            _ => pick(r, &[0.0, 1.0, 0.5, 0.999_999_94, f32::NAN]),
        };
        let pixels: Vec<[f32; 4]> = (0..pick(&mut r, &[1, 30, 4096, 9000]))
            .map(|_| [light(&mut r), light(&mut r), light(&mut r), alpha(&mut r)])
            .collect();
        // Runs as a document's tiles give them: of any length.
        let mut runs: Vec<&[[f32; 4]]> = Vec::new();
        let mut rest = pixels.as_slice();
        while !rest.is_empty() {
            let (run, more) = rest.split_at(1 + r.below(rest.len().min(5000)));
            runs.push(run);
            rest = more;
        }
        let refuse_at = if round % 4 == 0 {
            1 + r.below(4) as u64
        } else {
            0
        };
        let same = |want: Result<Vec<f32>, String>, job: Job, form: usize| {
            let (got, control) = controlled(refuse_at, |control| {
                live::float_export(&runs, form, control)
            });
            let told = |answer: Result<Vec<f32>, String>| {
                answer.map(|v| v.into_iter().map(bit).collect::<Vec<_>>())
            };
            assert!(told(got) == told(want), "{round} {form}");
            same_job(&control, &job, "export");
        };
        for (container, form) in forms {
            let job = Job::refusing(refuse_at);
            let want = old_float::export_samples(&runs, container, JobContext::new(&job));
            same(want, job, form);
        }
        let job = Job::refusing(refuse_at);
        let translucent = runs.iter().any(|run| live::float_translucent(run));
        let want = old_float::gray_samples(&runs, JobContext::new(&job));
        if let Ok((alpha, _)) = &want {
            assert_eq!(translucent, *alpha);
        }
        same(want.map(|w| w.1), job, if translucent { 4 } else { 3 });
    }
}

#[test]
fn a_float_opens_charge_and_sentences_are_the_same() {
    let containers = [
        FloatContainer::Tiff,
        FloatContainer::Exr,
        FloatContainer::Radiance,
        FloatContainer::HostStill,
    ];
    let mut r = Random(4222);
    for (code, container) in (0..).zip(containers) {
        for w in [0, 1, 9_999, 10_000, 10_001, u32::MAX] {
            for h in [0, 1, 10_000] {
                let own = u64::from(w) * u64::from(h) * 16 + 1024 * 1024;
                for seam in [
                    0,
                    u64::MAX,
                    u64::MAX - own,
                    (u64::MAX - own).saturating_add(1),
                    r.next() >> r.below(64),
                ] {
                    assert_eq!(
                        live::float_scratch(code, (w, h), seam),
                        old_float::open_scratch(container, (w, h), seam),
                        "{w} {h} {seam}"
                    );
                }
            }
        }
        for (category, label, error) in [
            ("capacity", "a.exr", "too much"),
            ("decode", "p/\u{e9} \"x\"", ""),
            ("profile", "", "{} %s $x ${y}"),
        ] {
            assert_eq!(
                live::float_problem(code, category, label, error),
                old_float::problem(container, category, label, error)
            );
        }
    }
}

// ------------------------------------------------------ a host's pixels --

const LAYOUTS: [&str; 20] = [
    "rgba8",
    "rgba8_premultiplied",
    "rgb8",
    "bgra8",
    "bgra8_opaque",
    "rgba8_opaque",
    "rgba16_le",
    "rgba16_le_premultiplied",
    "rgb16_le",
    "rgba16_le_opaque",
    "rgba16_le_left12",
    "rgba16_le_opaque_left12",
    "rgba16_le_premultiplied_left12",
    "rgb10_packed_le",
    "rgba32f_le",
    "rgba32f_le_premultiplied",
    "rgba32f_le_opaque",
    "argb16_be",
    "argb16_be_premultiplied",
    "argb16_be_opaque",
];

/// Both plans of a buffer, or the one refusal.
fn plans(
    name: &str,
    size: (u32, u32),
    row_bytes: usize,
    length: usize,
    orientation: u32,
    profile: usize,
    profiled: bool,
) -> Option<(live::HostPixelPlan, old::HostPixelPlan)> {
    let layout = live::host_layout(name).unwrap();
    let was = old::HostLayout::parse(name).unwrap();
    assert_eq!(live::host_form(layout), (was.depth, was.is_float()));
    let got = live::host_plan(
        size,
        row_bytes,
        length,
        layout,
        orientation,
        profile,
        profiled,
    );
    let want =
        old::HostPixelPlan::plan(size, row_bytes, length, was, orientation, profile, profiled);
    match (got, want) {
        (Ok(got), Ok(want)) => {
            let told = ((want.width, want.height), want.scratch_bytes);
            assert_eq!(live::host_told(&got), told);
            Some((got, want))
        }
        (got, want) => {
            let case = format!("{name} {size:?} {row_bytes} {length} {orientation} {profile}");
            assert_eq!(got.err(), want.err(), "{case}");
            None
        }
    }
}

fn stride(name: &str) -> usize {
    match name {
        "rgb8" => 3,
        "rgb16_le" => 6,
        _ if name.contains("32f") => 16,
        _ if name.contains("16") => 8,
        _ => 4,
    }
}

/// Every reader of the buffer, both ways.
fn same_reads(
    (got, want): &(live::HostPixelPlan, old::HostPixelPlan),
    input: &[u8],
    refuse_at: u64,
    case: &str,
) {
    let (depth, float) = (want.layout.depth, want.layout.is_float());
    macro_rules! both {
        ($new:expr, $old:expr, $told:expr) => {{
            let job = Job::refusing(refuse_at);
            let was: Result<_, String> = $old(JobContext::new(&job));
            let (now, control) = controlled(refuse_at, $new);
            assert!(now.map($told) == was, "{case} at {refuse_at}");
            same_job(&control, &job, case);
        }};
    }
    if depth == 8 {
        both!(
            |control| live::host_byte(got, input, control),
            |job| want.byte(input, job),
            |v: Vec<u8>| v
        );
    } else if !float {
        both!(
            |control| live::host_typed(got, input, control),
            |job| want.typed(input, job),
            |v: Vec<[u16; 4]>| v
        );
        for transfer in [HdrTransfer::Pq, HdrTransfer::Hlg] {
            let luma = [0.2627, 0.678, 0.0593];
            both!(
                |control| live::host_signal(got, input, transfer, luma, control).map(|v| bits(&v)),
                |job| want
                    .signal(input, transfer, luma, job)
                    .map(|v| bits(v.as_chunks().0)),
                |v| v
            );
        }
    } else {
        both!(
            |control| live::host_linear(got, input, control).map(|v| bits(&v)),
            |job| want.linear(input, job).map(|v| bits(v.as_chunks().0)),
            |v| v
        );
    }
}

#[test]
fn every_layout_reads_every_code_the_same() {
    let mut r = Random(4223);
    for name in LAYOUTS {
        let each = stride(name);
        let (w, h) = (256u32, 256u32);
        for orientation in 1..=8 {
            // Every 16-bit code on each channel; an alpha is at an edge or any.
            let mut input = Vec::new();
            for i in 0..w * h {
                if name.contains("32f") {
                    let alpha = pick(&mut r, &[0.0, -0.0, 1.0, 0.5, 1e-40, 1e-3, -0.5]);
                    let v = [light(&mut r), light(&mut r), light(&mut r), alpha];
                    let v = v.map(|v| if v.abs() <= 65504.0 { v } else { 0.25 });
                    input.extend(v.iter().flat_map(|v| v.to_le_bytes()));
                } else if name.contains("left12") {
                    let v = (i as u16) << 4;
                    for v in [v, !v & 0xFFF0, v.rotate_left(8) & 0xFFF0] {
                        input.extend(v.to_le_bytes());
                    }
                    input.extend(pick(&mut r, &[0u16, 1, 65535, 32768, i as u16]).to_le_bytes());
                } else if each == 8 || each == 6 {
                    let v = i as u16;
                    let a = pick(&mut r, &[0u16, 1, 255, 32768, 65534, 65535, v]);
                    for v in &[v, v.rotate_left(3), !v, a][..each / 2] {
                        input.extend(v.to_be_bytes());
                    }
                } else if name.contains("10") {
                    input.extend((r.next() as u32).to_le_bytes());
                } else {
                    let v = i as u8;
                    input.extend(&[v, v ^ 0x5A, 255 - v, (i / 256) as u8][..each]);
                }
            }
            let length = input.len();
            let row = w as usize * each;
            let plan = plans(name, (w, h), row, length, orientation, 9, true).unwrap();
            let refuse_at = if orientation % 3 == 0 { 5 } else { 0 };
            same_reads(&plan, &input, refuse_at, name);
        }
    }
}

#[test]
fn padded_buffers_of_any_bytes_read_the_same() {
    let mut r = Random(4224);
    for round in 0..12_000 {
        let name = LAYOUTS[round % 20];
        let (w, h) = (1 + r.below(9) as u32, 1 + r.below(9) as u32);
        let least = w as usize * stride(name);
        let row = least + pick(&mut r, &[0, 0, 1, 3, 16]);
        // The last row may end where its pixels do.
        let length = row * h as usize - pick(&mut r, &[0, row - least]);
        let (floats, left12) = (name.contains("32f"), name.contains("left12"));
        let byte = |r: &mut Random| {
            let any = r.next() as u8;
            match r.below(3) {
                1 | 2 if floats => 0x3F,
                _ if left12 && r.below(40) > 0 => any & 0xF0,
                _ => any,
            }
        };
        let input: Vec<u8> = (0..length).map(|_| byte(&mut r)).collect();
        let orientation = 1 + r.below(8) as u32;
        let plan = plans(name, (w, h), row, length, orientation, 9, true).unwrap();
        same_reads(&plan, &input, 0, name);
    }
}

#[test]
fn a_buffer_is_refused_the_same() {
    let mut r = Random(4225);
    for name in [
        "",
        "rgba",
        "RGBA8",
        "rgba8 ",
        "argb8",
        "rgba16_be",
        "rgba32f",
        "\u{e9}",
    ] {
        assert_eq!(
            live::host_layout(name).err(),
            old::HostLayout::parse(name).err()
        );
        assert!(live::host_layout(name).is_err());
    }
    let (mut read, mut refused) = (0, 0);
    for round in 0..300_000 {
        let name = LAYOUTS[round % 20];
        let side = |r: &mut Random| match r.below(6) {
            0 => pick(r, &[0, 1, 9_999, 10_000, 10_001, 65_536, u32::MAX]),
            _ => 1 + r.below(50) as u32,
        };
        let (w, h) = (side(&mut r), side(&mut r));
        let least = w as usize * stride(name);
        let row = match r.below(8) {
            0 => pick(&mut r, &[0, usize::MAX, usize::MAX / 2, 1 << 62]),
            1 => least.saturating_sub(1),
            _ => least + r.below(3),
        };
        let bound = row.saturating_mul(h as usize);
        let length = match r.below(8) {
            0 => pick(
                &mut r,
                &[0, usize::MAX, isize::MAX as usize, isize::MAX as usize + 1],
            ),
            1 => bound.saturating_add(1),
            2 => (bound - bound.min(row - least.min(row))).saturating_sub(1),
            _ => bound - bound.min(row - least.min(row)) + pick(&mut r, &[0, row - least.min(row)]),
        };
        let orientation = if r.below(9) == 0 {
            pick(&mut r, &[0, 9, u32::MAX, 257])
        } else {
            1 + r.below(8) as u32
        };
        let profile = if r.below(9) == 0 {
            pick(&mut r, &[0, 16 << 20, (16 << 20) + 1, usize::MAX])
        } else {
            500
        };
        let plan = plans(
            name,
            (w, h),
            row,
            length,
            orientation,
            profile,
            r.below(3) > 0,
        );
        read += usize::from(plan.is_some());
        refused += usize::from(plan.is_none());
    }
    assert!(read > 50_000 && refused > 50_000, "{read} {refused}");
}

/// What `doc_export_float.rs` did to a PQ export's pixels.
fn pq_codes(
    pixels: &[[f32; 4]],
    matrix: [[f64; 3]; 3],
    job: JobContext<'_>,
) -> Result<(Vec<[u16; 4]>, f64), String> {
    let row = |r: [f64; 3], v: [f64; 3]| r[0] * v[0] + r[1] * v[1] + r[2] * v[2];
    let ceiling = 10000.0 / 203.0;
    let (mut codes, mut peak) = (Vec::new(), 1.0_f64);
    for (i, pixel) in pixels.iter().enumerate() {
        job.every(i)?;
        let v = [pixel[0], pixel[1], pixel[2]].map(f64::from);
        let linear = matrix.map(|r| row(r, v));
        for v in linear {
            peak = peak.max(v.min(ceiling));
        }
        let signal = linear.map(|v| old_signal(v * 203.0));
        let code = |v: f64| (v * 65535.0).round().clamp(0.0, 65535.0) as u16;
        codes.push([
            code(signal[0]),
            code(signal[1]),
            code(signal[2]),
            code(f64::from(pixel[3].clamp(0.0, 1.0))),
        ]);
    }
    Ok((codes, peak))
}

/// The inverse PQ curve, as `hdr_transfer` had it.
fn old_signal(nits: f64) -> f64 {
    let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
    let (c1, c2, c3) = (
        3424.0 / 4096.0,
        2413.0 / 4096.0 * 32.0,
        2392.0 / 4096.0 * 32.0,
    );
    let p = (nits / 10000.0).clamp(0.0, 1.0).powf(m1);
    ((c1 + c2 * p) / (1.0 + c3 * p)).powf(m2)
}

#[test]
fn hdr_exports_write_the_same_codes_and_headroom() {
    let mut r = Random(4221);
    let mut stopped = 0;
    for round in 0..600 {
        // Past a check every 4,096 pixels, and a run cut anywhere.
        let count = if round % 20 == 0 {
            9000
        } else {
            1 + r.below(60)
        };
        let pixels: Vec<[f32; 4]> = (0..count)
            .map(|_| [(); 4].map(|()| light(&mut r)))
            .collect();
        let cut = r.below(count + 1);
        let runs = [&pixels[..cut], &pixels[cut..]];
        let matrix = MATRICES[round % 3];
        let refuse_at = if round % 40 == 0 {
            1 + r.below(3) as u64
        } else {
            0
        };
        let job = Job::refusing(refuse_at);
        let want = pq_codes(&pixels, matrix, JobContext::new(&job));
        let (got, control) =
            controlled(refuse_at, |control| live::pq_codes(&runs, &matrix, control));
        same_job(&control, &job, "pq");
        stopped += u32::from(want.is_err());
        match (got, want) {
            (Ok((codes, peak)), Ok((old, high))) => {
                assert_eq!(codes, old);
                assert_eq!(peak.to_bits(), high.to_bits());
            }
            (got, want) => assert_eq!(got, want),
        }
        let want = pixels
            .iter()
            .fold(1.0_f32, |m, p| m.max(p[0]).max(p[1]).max(p[2]));
        assert_eq!(live::float_peak(&runs).to_bits(), want.to_bits());
    }
    assert!(stopped > 5, "{stopped} were stopped");
}

#[test]
fn a_host_still_is_charged_the_same() {
    for (w, h) in [
        (1, 1),
        (4000, 3000),
        (10_000, 10_000),
        (10_001, 10_000),
        (0, 5),
        (u32::MAX, 2),
    ] {
        for profile in [0, 1, 3144, 16 << 20] {
            let old =
                live::pixel_count_of(w, h).map(|count| count as u64 * 16 + profile as u64 * 64);
            assert_eq!(live::host_still_seam(w, h, profile), old);
        }
    }
}
