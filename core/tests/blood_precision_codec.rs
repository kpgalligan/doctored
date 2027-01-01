//! The 16-bit PNG and TIFF codec of `blood/precision_codec.blood` against the Rust it replaced (`common/precision_codec_oracle.rs`):
//! files read whole with their refusals, checkpoints and reports, and files written into a sink that may fail.

use doctored_core::blood::probe_codecs as live;
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use doctored_core::precision_codec::{self as codec, PrecisionFormat};
use doctored_core::precision_image::PrecisionImage;

use crate::blood_metadata_write::{sidecar, theirs};
use crate::blood_png16::pixels;
use crate::blood_tiff_write::states_its_size;
use crate::codec_inputs;
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::kernel_parity::same_run;
use crate::precision_codec_oracle::{self as oracle, Decoded};
use crate::random_bits::Random;
use crate::tiff_inputs::{self, Form};
use crate::writing_sink::Sink;

const LABEL: &str = "~/a file é.png";
const LIMIT: u64 = 1 << 31;

fn decoded(bytes: &[u8], limit: u64, control: &DrJobControl) -> Result<Decoded, String> {
    let made = codec::decode(bytes, LABEL, limit, 7, Some(control))?;
    Ok(Decoded {
        size: made.image.dimensions(),
        pixels: made.image.to_rgba16()?,
        profile: made.image.profile().bytes().to_vec(),
        metadata: made.metadata,
        resolution: made.resolution,
        warnings: made.warnings,
    })
}

fn wanted(bytes: &[u8], limit: u64, job: JobContext) -> Result<Decoded, String> {
    // `DrJobControl::begin`.
    job.report(0.0, 1)?;
    oracle::decode_with_context(bytes, LABEL, limit, 7, 0, job)
}

/// Inspects `bytes` both ways, and decodes them both ways whole, then, one file in ten, stopped at two of their checkpoints.
fn same(random: &mut Random, bytes: &[u8]) -> Result<Decoded, String> {
    let case = || bytes.escape_ascii().to_string();
    let plan = codec::inspect(bytes, LABEL).map(|plan| format!("{plan:?}"));
    let job = Job::default();
    let want = oracle::inspect(bytes, LABEL, JobContext::new(&job));
    assert_eq!(plan, want.map(|plan| format!("{plan:?}")), "{}", case());
    if random.below(10) == 0 {
        let live = |control: &DrJobControl| decoded(bytes, LIMIT, control);
        same_run(random, &case(), live, |job| wanted(bytes, LIMIT, job));
    }
    let (answer, control) = controlled(0, |control| decoded(bytes, LIMIT, control));
    let job = Job::default();
    assert_eq!(
        answer,
        wanted(bytes, LIMIT, JobContext::new(&job)),
        "{}",
        case()
    );
    same_job(&control, &job, "a read");
    answer
}

#[test]
fn sixteen_bit_files_are_read_the_same() {
    let mut random = Random(4520);
    let mut read = [0; 2];
    let mut turned = 0;
    let mut said = std::collections::BTreeMap::<String, usize>::new();
    for round in 0..14_000 {
        let size = (1 + random.below(7) as u32, 1 + random.below(7) as u32);
        let kind = round % 2;
        let whole = match kind {
            0 => codec_inputs::png(&mut random, size, 16, false),
            _ => codec_inputs::tiff(&mut random, size, 16, false),
        };
        let mut take = |random: &mut Random, bytes: &[u8]| match same(random, bytes) {
            Ok(made) => {
                read[kind] += 1;
                turned += usize::from(made.size != size);
                for warning in made.warnings {
                    *said.entry(warning).or_default() += 1;
                }
            }
            Err(why) => *said.entry(why).or_default() += 1,
        };
        take(&mut random, &whole);
        for _ in 0..5 {
            let mut bytes = whole.clone();
            tiff_inputs::spoil(&mut random, &mut bytes);
            take(&mut random, &bytes);
        }
        if round % 400 < 2 {
            for end in 0..whole.len() {
                take(&mut random, &whole[..end]);
            }
        }
    }
    assert!(
        read[0] > 5000 && read[1] > 9000 && turned > 1200,
        "{read:?} {turned}"
    );
    // Each of the module's own sentences.
    for part in [
        "genuine unsigned Gray/GrayA/RGB/RGBA16 input is required",
        "genuine Gray/GrayA/RGB/RGBA16 PNG input is required",
        "only unsigned integer samples",
        "planar or multipage TIFF",
        "RGBA TIFF must declare",
        "GrayA TIFF must declare",
        "animated PNG",
        "must carry a Gray ICC profile or none",
        "oversized ICC tag",
        "HDR/CICP",
        "only 16-bit PNG and TIFF are supported",
        "interpreted as sRGB; no pixel",
        "interpreted as sRGB-encoded gray",
        "“Ink ",
    ] {
        let heard: usize = said
            .iter()
            .filter(|(why, _)| why.contains(part))
            .map(|(_, n)| n)
            .sum();
        assert!(heard > 40, "{part}: {heard}");
    }
}

#[test]
fn larger_files_poll_and_turn_the_same() {
    // Past the 4,096 pixels between two checks of a loop, and past the 64 KiB between two of a stream.
    let mut random = Random(4521);
    let mut read = 0;
    for round in 0..90 {
        let size = [(97, 131), (300, 211), (4096, 3), (4095, 2), (1, 8193)][random.below(5)];
        let whole = match round % 2 {
            0 => codec_inputs::png(&mut random, size, 16, false),
            _ => codec_inputs::tiff(&mut random, size, 16, false),
        };
        let live = |control: &DrJobControl| decoded(&whole, LIMIT, control);
        let made = same_run(&mut random, &format!("{round}: {size:?}"), live, |job| {
            wanted(&whole, LIMIT, job)
        });
        read += usize::from(made.is_some());
    }
    assert!(read > 40, "{read}");
}

#[test]
fn every_checkpoint_of_a_read_stops_it() {
    let mut random = Random(4522);
    for (kind, grays) in [(0, false), (1, false), (0, true), (1, true)] {
        let mut done = 0;
        while done < 3 {
            let size = (70, 131);
            let whole = match kind {
                0 => codec_inputs::png(&mut random, size, 16, grays),
                _ => codec_inputs::tiff(&mut random, size, 16, grays),
            };
            let job = Job::default();
            if wanted(&whole, LIMIT, JobContext::new(&job)).is_err() {
                continue;
            }
            done += 1;
            for at in 1..=job.seen.get() {
                let (made, control) = controlled(at, |control| decoded(&whole, LIMIT, control));
                let stopped = Job::refusing(at);
                let want = wanted(&whole, LIMIT, JobContext::new(&stopped));
                assert_eq!(want, Err("operation cancelled".into()));
                assert_eq!(made, want, "stopped at {at}");
                same_job(&control, &stopped, "a stopped read");
            }
        }
    }
}

#[test]
fn a_reads_limits_are_the_same_from_both_sides() {
    let mut random = Random(4523);
    let samples = pixels(&mut random, 6);
    let image = PrecisionImage::from_rgba16(3, 2, samples, IccProfile::srgb(), None).unwrap();
    let mut sink = Sink::default();
    let side = Default::default();
    let control = DrJobControl::default();
    live::encode(&image, &mut sink, PrecisionFormat::Png, &side, &control).unwrap();
    let bytes = sink.bytes;
    let header = bytes.len() as u64 + 256 * 1024 * 1024 + 7;
    let whole = header + 34 * 6;
    for limit in [0, 1, header - 1, header, whole - 1, whole, u64::MAX] {
        let job = Job::default();
        let got = decoded(&bytes, limit, &DrJobControl::default());
        assert_eq!(got, wanted(&bytes, limit, JobContext::new(&job)), "{limit}");
        assert_eq!(got.is_ok(), limit >= whole);
    }
    // The encoded input's own cap: a buffer the system never fills, since only its start is read.
    for length in [1 << 30, (1 << 30) + 1] {
        let mut bytes = vec![0; length];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        let plan = codec::inspect(&bytes, LABEL).map(|_| ());
        let job = Job::default();
        let want = oracle::inspect(&bytes, LABEL, JobContext::new(&job)).map(|_| ());
        assert_eq!(plan, want);
        assert_eq!(
            plan.unwrap_err().contains("exceeds 1 GiB"),
            length > 1 << 30
        );
    }
    // The pixel limit, by the header alone.
    for (width, height) in [(10_000, 10_000), (10_000, 10_001), (u32::MAX, u32::MAX)] {
        let form = Form {
            little: true,
            big: false,
        };
        let fields = vec![
            form.longs(256, &[width]),
            form.longs(257, &[height]),
            form.shorts(258, &[16]),
            form.shorts(262, &[1]),
            form.longs(273, &[16]),
            form.longs(279, &[4]),
        ];
        let bytes = form.file(&[0; 8], &[fields]);
        let plan = codec::inspect(&bytes, LABEL).map(|plan| format!("{plan:?}"));
        let job = Job::default();
        let want = oracle::inspect(&bytes, LABEL, JobContext::new(&job));
        assert_eq!(plan, want.map(|plan| format!("{plan:?}")));
        assert_eq!(plan.is_ok(), height == 10_000);
    }
    for _ in 0..100_000 {
        let size = (random.below(20_000) as u32, random.below(12_000) as u32);
        let want = oracle::encode_dimensions_scratch(size);
        assert_eq!(live::encode_scratch(size), want);
    }
}

#[test]
fn sixteen_bit_files_are_written_the_same() {
    let mut random = Random(4524);
    for round in 0..3000 {
        let size = match round % 60 {
            0 => (300, 41),
            1 => (257, 65),
            2 => (4097, 2),
            _ => (1 + random.below(9) as u32, 1 + random.below(9) as u32),
        };
        let samples = pixels(&mut random, (size.0 * size.1) as usize);
        let image =
            PrecisionImage::from_rgba16(size.0, size.1, samples.clone(), IccProfile::srgb(), None);
        let image = image.unwrap();
        let side = sidecar(&mut random, size);
        for (format, name) in [
            (PrecisionFormat::Png, "png"),
            (PrecisionFormat::Tiff, "tiff"),
        ] {
            let written = |random: &mut Random, sink: &Sink| {
                let live = |control: &DrJobControl| {
                    let mut out = sink.clone();
                    let made = live::encode(&image, &mut out, format, &side, control);
                    Ok((made, out))
                };
                let want = |job: JobContext| {
                    let mut out = sink.clone();
                    let made =
                        oracle::encode((size, &samples), &mut out, format, &theirs(&side), job);
                    Ok((made, out))
                };
                same_run(random, &format!("{round} {name} {size:?}"), live, want).unwrap()
            };
            let (made, whole) = written(&mut random, &Sink::default());
            assert_eq!(made, Ok(()));
            if round % 60 < 4 {
                for good in 0..whole.calls.len().min(60) {
                    let _ = written(&mut random, &Sink::failing(good));
                }
                let short = Sink {
                    short: 7,
                    ..Sink::default()
                };
                let _ = written(&mut random, &short);
            }
            // The profile among the sidecar's is no profile.
            if side.icc.is_none() && states_its_size(&side, size) {
                let back = codec::decode(&whole.bytes, LABEL, LIMIT, 0, None).unwrap();
                assert!(back.image.to_rgba16().unwrap() == samples);
            }
        }
    }
}

#[test]
fn a_saved_files_packets_are_capped_the_same() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.tiff");
    let path = path.to_str().unwrap();
    let image = PrecisionImage::from_rgba16(1, 1, vec![[9; 4]], IccProfile::srgb(), None).unwrap();
    let cap = 16 * 1024 * 1024;
    let scratch = oracle::encode_dimensions_scratch((1, 1)).unwrap();
    for (length, other) in [(cap, 0), (cap + 1, 0), (10, 1), (10, 0)] {
        let metadata = doctored_core::metadata::Metadata {
            xmp: Some(vec![b' '; length].into()),
            iptc: Some(vec![7; 20].into()),
            ..Default::default()
        };
        // What the packets, the image and the encoder need, to the byte.
        let limit = image.retained_bytes() + length as u64 + 20 + scratch;
        let made = codec::save(
            &image,
            &metadata,
            Default::default(),
            path,
            PrecisionFormat::Tiff,
            true,
            true,
            limit,
            other,
            None,
        );
        match (length > cap, other) {
            (true, _) => assert_eq!(
                made,
                Err(format!(
                    "high-depth capacity for {path}: metadata packet exceeds 16 MiB"
                ))
            ),
            (_, 1) => assert!(made
                .unwrap_err()
                .contains(&format!("needs {} bytes", limit + 1))),
            _ => assert!(made.is_ok(), "{made:?}"),
        }
    }
}

/// A tag that is no 16-bit number is refused in the same words at the same place.
#[test]
fn a_16_bit_file_s_odd_tags_are_told_the_same() {
    let mut random = Random(4441);
    let (mut read, mut wide) = (0, 0);
    for form in tiff_inputs::FORMS {
        let fields = vec![
            form.longs(256, &[2]),
            form.longs(257, &[1]),
            form.shorts(258, &[16, 16, 16]),
            form.shorts(259, &[1]),
            form.shorts(262, &[2]),
            form.longs(273, &[16]),
            form.shorts(277, &[3]),
            form.longs(279, &[32]),
            form.shorts(339, &[1, 1, 1]),
        ];
        tiff_inputs::awkward(
            form,
            &fields,
            &[
                258, 259, 262, 277, 278, 284, 317, 322, 323, 324, 325, 338, 339,
            ],
            |fields| match same(&mut random, &form.file(&[7; 32], &[fields])) {
                Ok(_) => read += 1,
                Err(why) => {
                    wide += usize::from(why.contains("did not have the expected value type"))
                }
            },
        );
    }
    assert!(read > 20 && wide > 20, "{read} {wide}");
}

/// A list the decoder took under its own limit and this open's refuses, in the sentence of that tag. No other tag's list can be as long.
#[test]
fn a_list_of_sample_formats_past_the_limit_is_refused_the_same() {
    let mut random = Random(4443);
    let form = tiff_inputs::FORMS[0];
    for (count, held) in [(524_288, true), (524_289, false)] {
        let fields = vec![
            form.longs(256, &[2]),
            form.longs(257, &[1]),
            form.shorts(258, &[16, 16, 16]),
            form.shorts(259, &[1]),
            form.shorts(262, &[2]),
            form.longs(273, &[16]),
            form.shorts(277, &[3]),
            form.longs(279, &[12]),
            form.shorts(339, &vec![1; count]),
        ];
        let why = same(&mut random, &form.file(&[7; 12], &[fields])).err();
        let limited = why.as_ref().is_some_and(|why| {
            why.starts_with("high-depth depth for") && why.ends_with("limits exceeded")
        });
        assert_eq!(limited, !held, "{count} {why:?}");
    }
}
