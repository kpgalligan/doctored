//! A layered export's rules, numbers and sentences in `blood/psd_export_{preflight,words,plans}.blood` against the Rust they replaced
//! (`common/psd_export_preflight_oracle.rs`): whole reports of random documents of every mode, depth and container, each refusal and limit
//! from both sides, every count of a sentence, names odd, long and repeated, and every save's plan.

use doctored_core::blood::probe_psd::{BlendMode, LayeredContainer as Live};
use doctored_core::blood::probe_psd_export::{
    self as live, Adjustment, Encoded, Entry, Inventory, Mask, Report, Style,
};
use doctored_core::metadata::Resolution;
use doctored_core::style::{BlendIfChannel, Knockout};

use crate::blood_psd_export_encode::name;
use crate::psd_export_preflight_oracle as old;
use crate::psd_framing_replaced_oracle::LayeredContainer;
use crate::random_bits::{Random, EDGES};

const CONTAINERS: [(Live, LayeredContainer); 3] = [
    (Live::Psd, LayeredContainer::Psd),
    (Live::Psb, LayeredContainer::Psb),
    (Live::Tiff, LayeredContainer::Tiff),
];

// ------------------------------------------------------------- the oracle's --

fn old_entry(of: &Entry, cmyk: bool) -> old::ExportEntry {
    let [group, visible, clipped, described, retained_source, warp, locked, link_group] = of.flags;
    let baked = of.style.as_ref().is_some_and(|s| s.bake.is_some());
    old::ExportEntry {
        name: of.name.clone(),
        group,
        visible,
        clipped,
        blend: of.blend,
        opacity: of.opacity,
        offset: of.offset,
        planes: vec![of.plane; if cmyk { 5 } else { 4 }],
        mask: of.mask.as_ref().map(|m| old::ExportMask {
            width: m.size.0,
            height: m.size.1,
            density: m.density,
            feather: m.feather,
            linked: m.linked,
            vector: m.vector,
        }),
        adjustment: of.adjustment.as_ref().map(|a| old::ExportAdjustment {
            op: a.op.clone(),
            // As the record walks asked for it: of a layer that is baked, where anything is.
            inexact: a
                .inside
                .as_ref()
                .filter(|_| a.encoded.is_none() || baked)
                .and_then(|inside| old::bake_inexact(clipped, inside.as_deref())),
            encoded: a.encoded.as_ref().map(|e| old::Encoded {
                key: e.key,
                kind: e.kind,
                body: vec![0; e.body],
                unwritten: e.unwritten,
                companion: e.companion.map(|len| (*b"CgEd", vec![0; len])),
            }),
        }),
        style: of.style.clone().map(|s| old::ExportStyle {
            effects: s.effects,
            fill_opacity: s.fill_opacity,
            blend_if: s.blend_if,
            knockout: s.knockout,
            blend_interior: s.blend_interior,
            masked: s.masked,
            clip_base: s.clip_base,
            bake: s.bake,
            writes_effects: s.writes_effects,
            block_bytes: s.block_bytes,
        }),
        described,
        retained_source,
        warp,
        locked,
        link_group,
    }
}

fn old_inventory(of: &Inventory) -> old::ExportInventory {
    old::ExportInventory {
        width: of.size.0,
        height: of.size.1,
        sample_bytes: of.sample_bytes,
        cmyk: of.mode[0],
        gray: of.mode[1],
        lab: of.mode[2],
        profile_bytes: of.profile_bytes,
        tail_bytes: of.tail_bytes,
        profile_name: of.profile_name.clone(),
        resolution: of.resolution,
        channels: of.channels,
        spot_channels: of.spots.0,
        spot_name_units: of.spots.1,
        has_guides: of.has[0],
        sampler_sizes_lost: of.has[1],
        comps: of.comps[0],
        comps_written: of.comps[1],
        comps_narrowed: old::Narrowed {
            refused: of.narrowed[0],
            rasterized: of.narrowed[1],
            keys: of.narrowed[2],
        },
        path_losses: of.path_losses.clone(),
        has_metadata: of.has[2],
        nondefault_global_light: of.has[3],
        background_unwritable: of.has[4],
        entries: of
            .entries
            .iter()
            .map(|e| old_entry(e, of.mode[0]))
            .collect(),
    }
}

fn old_report(
    of: &old::ExportInventory,
    container: LayeredContainer,
    layers: bool,
    [file, envelope]: [u64; 2],
) -> Report {
    let mode = if layers {
        old::PsdExportMode::Layers
    } else {
        old::PsdExportMode::Flattened
    };
    let made = old::preflight(of, container, mode, file, envelope);
    Report {
        refusal: made.refusal,
        losses: made.losses,
        observations: made.observations,
        numbers: [
            made.layer_count as u64,
            made.group_count as u64,
            made.worst_case_bytes,
            made.bake_scratch_bytes,
            made.held_bytes,
        ],
    }
}

// ------------------------------------------------------------- the inputs --

fn side(r: &mut Random, edges: &[u32]) -> u32 {
    if r.below(12) == 0 {
        edges[r.below(edges.len())]
    } else {
        1 + (r.next() >> (52 + r.below(8))) as u32
    }
}

const SIDES: [u32; 9] = [
    0,
    1,
    29_999,
    30_000,
    30_001,
    299_999,
    300_000,
    300_001,
    u32::MAX,
];

fn float(r: &mut Random) -> f32 {
    match r.below(6) {
        0 => EDGES[r.below(EDGES.len())],
        1 => f32::from_bits(r.next() as u32),
        2 => 1.0,
        3 => r.below(201) as f32 / 200.0,
        _ => r.unit(),
    }
}

fn style(r: &mut Random) -> Style {
    const EFFECTS: [&str; 4] = ["drop_shadow", "stroke", "satin", "color_overlay"];
    const CHANNELS: [BlendIfChannel; 5] = [
        BlendIfChannel::Gray,
        BlendIfChannel::Red,
        BlendIfChannel::Green,
        BlendIfChannel::Cyan,
        BlendIfChannel::Black,
    ];
    let bake = [
        "stroke is under 1 pixel",
        "",
        "mask has density or feather",
        "é",
    ];
    Style {
        effects: (0..r.below(4))
            .map(|_| EFFECTS[r.below(4)].into())
            .collect(),
        fill_opacity: float(r),
        blend_if: (0..[0, 0, 1, 2, 4][r.below(5)])
            .map(|_| CHANNELS[r.below(5)])
            .collect(),
        knockout: [Knockout::None, Knockout::Shallow, Knockout::Deep][r.below(3)],
        blend_interior: r.below(3) == 0,
        masked: r.below(2) == 0,
        clip_base: r.below(2) == 0,
        bake: (r.below(3) == 0).then(|| bake[r.below(4)].into()),
        writes_effects: r.below(2) == 0,
        block_bytes: r.next() >> (40 + r.below(24)),
    }
}

fn adjustment(r: &mut Random, cmyk: bool) -> Adjustment {
    const OPS: [&str; 5] = ["gradient_map", "color_lookup", "levels", "", "sepia"];
    Adjustment {
        op: OPS[r.below(5)].into(),
        encoded: (r.below(2) == 0).then(|| Encoded {
            key: [*b"levl", *b"mixr", [0xFF, b'a', 0xC3, 0xA9]][r.below(3)],
            kind: ["Levels", "Channel Mixer"][r.below(2)],
            unwritten: [None, Some("has a hidden row, which is not written.")][r.below(2)],
            body: r.below(300),
            companion: (r.below(3) == 0).then(|| r.below(90)),
        }),
        inside: (!cmyk).then(|| (r.below(2) == 0).then(|| name(r))),
    }
}

fn entry(r: &mut Random, size: (u32, u32), cmyk: bool) -> Entry {
    let wide = [0, 30_000, 30_001, 300_000, 300_001, 100_000_000, 1 << 62];
    let plane = match r.below(10) {
        0 => (wide[r.below(7)], [1, 2, 10_000, 30_001][r.below(4)]),
        // About the 100 MP a baked layer may have.
        1 => (10_000, 9_999 + r.below(3) as u64),
        2..=4 => (size.0.into(), size.1.into()),
        _ => (r.below(40) as u64, r.below(40) as u64),
    };
    let flag = |r: &mut Random, one_in: usize| r.below(one_in) == 0;
    Entry {
        name: name(r),
        flags: [
            flag(r, 4),
            !flag(r, 4),
            flag(r, 4),
            flag(r, 5),
            flag(r, 6),
            flag(r, 6),
            flag(r, 6),
            flag(r, 6),
        ],
        blend: if flag(r, 2) {
            BlendMode::Normal
        } else {
            BlendMode::from_c(r.below(28) as i32).unwrap()
        },
        opacity: float(r),
        offset: if flag(r, 2) {
            (0, 0)
        } else {
            (r.below(3) as i32 - 1, r.next() as i32)
        },
        plane,
        mask: flag(r, 3).then(|| Mask {
            size: (side(r, &SIDES), side(r, &SIDES)),
            density: if flag(r, 8) { float(r) } else { 1.0 },
            feather: if flag(r, 8) { float(r) } else { 0.0 },
            linked: flag(r, 2),
            vector: flag(r, 3),
        }),
        adjustment: flag(r, 3).then(|| adjustment(r, cmyk)),
        style: flag(r, 2).then(|| style(r)),
    }
}

fn inventory(r: &mut Random) -> Inventory {
    let mode = [
        [false; 3],
        [true, false, false],
        [false, true, false],
        [false, false, true],
    ][r.below(4)];
    let size = (side(r, &SIDES), side(r, &SIDES));
    let count = |r: &mut Random| [0, 0, 1, 2, 7][r.below(5)];
    let spots = [0, 0, 1, 2, 51, 52, 53, 55, 56, 70][r.below(10)];
    let comps = count(r);
    let tails = if r.below(30) == 0 { 4 } else { 3 };
    let mut entries: Vec<Entry> = (0..[1, 1, 0, 2, 3, 6][r.below(6)])
        .map(|_| entry(r, size, mode[0]))
        .collect();
    if r.below(8) == 0 {
        // A plain raster, or one short of it.
        let mut plain = entries.pop().unwrap_or_else(|| entry(r, size, mode[0]));
        plain.flags = [false, true, false, false, false, false, false, false];
        (plain.mask, plain.style, plain.adjustment) = (None, None, None);
        (plain.opacity, plain.offset) = (1.0, (0, 0));
        (plain.blend, plain.plane) = (BlendMode::Normal, (size.0.into(), size.1.into()));
        match r.below(6) {
            0 => plain.flags[r.below(8)] ^= true,
            1 => plain.offset.1 = 1,
            2 => plain.plane.0 += 1,
            _ => {}
        }
        entries = vec![plain];
    }
    Inventory {
        size,
        sample_bytes: [1, 2, 4][r.below(3)],
        mode,
        profile_bytes: r.next() >> (if r.below(20) == 0 { r.below(64) } else { 50 }),
        tail_bytes: [0, 0, 1234, u64::MAX][r.below(tails)],
        profile_name: name(r),
        resolution: Resolution {
            x: float(r),
            y: [72.0, 300.0, float(r)][r.below(3)],
        },
        channels: spots as usize + count(r),
        spots: (spots, r.below(900) as u64),
        has: std::array::from_fn(|_| r.below(3) == 0),
        comps: [
            comps,
            if r.below(4) == 0 {
                count(r).min(comps)
            } else {
                comps
            },
        ],
        narrowed: std::array::from_fn(|_| count(r)),
        path_losses: (0..count(r)).map(|_| name(r)).collect(),
        entries,
    }
}

// --------------------------------------------------------------- the tests --

/// The forecast of a reopen that the envelope is held to, found between two limits.
fn peak(of: &old::ExportInventory, container: LayeredContainer, layers: bool) -> u64 {
    let losses = |envelope| {
        old_report(of, container, layers, [u64::MAX, envelope])
            .losses
            .len()
    };
    let (mut low, mut high, without) = (0u64, u64::MAX, losses(u64::MAX));
    while low < high {
        let middle = low + (high - low) / 2;
        if losses(middle) == without {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

#[test]
fn whole_reports_are_the_same_at_limits_from_both_sides() {
    let mut r = Random(4161);
    let mut sentences = std::collections::BTreeSet::new();
    for round in 0..150_000 {
        let of = inventory(&mut r);
        let before = old_inventory(&of);
        for (container, its) in CONTAINERS {
            for layers in [false, true] {
                let open = old_report(&before, its, layers, [u64::MAX; 2]);
                let worst = open.numbers[2];
                let mut limits = vec![[its.max_file_bytes(), live::import_envelope_bytes()]];
                if round % 4 == 0 {
                    let peak = peak(&before, its, layers);
                    limits.push([worst, peak]);
                    limits.push([worst.saturating_sub(1), peak.saturating_sub(1)]);
                }
                for limits in limits {
                    let got = live::report(&of, container, layers, limits);
                    let want = old_report(&before, its, layers, limits);
                    assert_eq!(
                        got, want,
                        "round {round}: {of:#?}\n{container:?} {layers} {limits:?}"
                    );
                    let kind = |s: &String| {
                        s.split(['“', '”', '(', ')'])
                            .map(no_digits)
                            .step_by(2)
                            .collect::<String>()
                    };
                    for said in got
                        .refusal
                        .iter()
                        .chain(&got.losses)
                        .chain(&got.observations)
                    {
                        if sentences.len() < 4_000 {
                            sentences.insert(kind(said));
                        }
                    }
                }
            }
        }
    }
    // Every sentence a report may hold was said: a text of each, whatever it names.
    for part in [
        "This canvas is ",
        " bytes as a PSD, past",
        " bytes as a PSB, past",
        " bytes as a layered TIFF, past",
        "has no Photoshop record in a CMYK file",
        "layer style needs baking",
        " pixels; the PSB format stores",
        "The mask on  is ",
        "past the 100 MP layer limit",
        "a group's effects cannot be rasterized",
        "has density or feather; a PSD mask",
        "but its style is rasterized for this file",
        "has a layer style Photoshop cannot hold on an adjustment record",
        "Gradient Map record",
        "Color Lookup record",
        "has no Photoshop record and is written as a pixel layer",
        "clipped to the layer beneath it and inside group",
        "which has its own blend mode",
        "has a hidden row",
        "re-editable description",
        "embedded RAW source",
        "persisted warp field",
        "link group; PSD has no",
        "The vector mask on",
        "is linked to its layer",
        "treats as the Background",
        "The flattened mode writes one",
        "saved channels are not written",
        "a PSD holds at most 56 channels",
        "writes TIFF spot channels only",
        "writes PSD spot channels only",
        "Guides and the ruler",
        "Color sampler sample sizes",
        " layer comp is not written",
        " layer comps are not written",
        " layer comp records a layer style a PSD",
        " layer comps record a layer style a PSD",
        " layer comp records the appearance",
        " layer comps record the appearance",
        " layer comp records a Blend If",
        " layer comps record a Blend If",
        "EXIF/XMP/IPTC",
        "global light direction",
        "layered import envelope",
        "is written as a Photoshop",
        "it is written as Photoshop layer effects",
        "written as Photoshop's own",
        "beyond Normal, Multiply, Screen",
        "outside the qualified set",
        "only at 100 % Fill",
        "Dissolve's dither",
        "Adjustment layer  is a clipping base",
        "Layer  is a clipping base in ",
        " is clipped; it reopens",
        "1/255 steps",
        "ordinary CIELab TIFF",
        "straight (unassociated)",
        "stored against white",
        "spot channels are written as",
        "No profile is embedded",
        "The embedded CMYK",
        "The embedded Gray",
        "The embedded RGB",
    ] {
        // The digits and what stands in brackets are left out of both.
        let part = part
            .split(['(', ')'])
            .step_by(2)
            .map(no_digits)
            .collect::<String>();
        assert!(
            sentences.iter().any(|s| s.contains(&part)),
            "never said: {part}"
        );
    }
}

fn no_digits(text: &str) -> String {
    text.chars().filter(|c| !c.is_ascii_digit()).collect()
}

#[test]
fn a_fills_percentage_and_a_resolution_are_worded_the_same_over_every_float() {
    let mut r = Random(4162);
    let mut of = inventory(&mut r);
    of.mode = [false; 3];
    of.size = (9, 9);
    of.entries = vec![entry(&mut r, (9, 9), false)];
    let one = &mut of.entries[0];
    (one.adjustment, one.mask, one.plane, one.flags) = (None, None, (9, 9), [false; 8]);
    let mut plain = style(&mut r);
    plain.bake = None;
    one.style = Some(plain);
    for round in 0..300_000u32 {
        let bits = |r: &mut Random| f32::from_bits(r.next() as u32);
        let fill = if round < 20_001 {
            round as f32 / 20_000.0
        } else {
            bits(&mut r)
        };
        of.entries[0].style.as_mut().unwrap().fill_opacity = fill;
        of.resolution = Resolution {
            x: bits(&mut r),
            y: fill,
        };
        let limits = [u64::MAX; 2];
        let got = live::report(&of, Live::Psd, true, limits);
        let want = old_report(&old_inventory(&of), LayeredContainer::Psd, true, limits);
        assert_eq!(got, want, "{fill:?} {:?}", of.resolution);
    }
}

#[test]
fn a_document_of_many_long_names_is_told_the_same() {
    let mut r = Random(4163);
    let mut of = inventory(&mut r);
    of.size = (40, 40);
    of.entries = (0..3_000)
        .map(|_| entry(&mut r, (40, 40), of.mode[0]))
        .collect();
    for (k, one) in of.entries.iter_mut().enumerate() {
        one.name = match k % 3 {
            0 => "the same name".into(),
            1 => "漢🎨é".repeat(k),
            _ => String::new(),
        };
    }
    of.path_losses = (0..500)
        .map(|k| format!("path {k} {}", "é".repeat(k)))
        .collect();
    let before = old_inventory(&of);
    for (container, its) in CONTAINERS {
        for layers in [false, true] {
            let limits = [its.max_file_bytes(), 1];
            let got = live::report(&of, container, layers, limits);
            assert!(got == old_report(&before, its, layers, limits));
        }
    }
}

#[test]
fn every_limitation_is_the_same() {
    for (container, its) in CONTAINERS {
        for depth in [8, 16, 32] {
            let want = old::general_limitations(its, depth);
            assert_eq!(live::limitations(container, Some(depth)), want);
        }
        let want = old::cmyk_general_limitations(its);
        assert_eq!(live::limitations(container, None), want);
        let want = [
            old::first_limitation_gray(its, false),
            old::first_limitation_gray(its, true),
            old::DUOTONE_LIMITATION,
            old::first_limitation_lab(its),
            old::STYLES_AND_ADJUSTMENTS,
        ];
        for (which, want) in (0..).zip(want) {
            assert_eq!(live::mode_limitation(which, container), want);
        }
    }
}

#[test]
fn the_refusals_that_name_a_layer_are_the_same() {
    let mut r = Random(4164);
    for _ in 0..3_000 {
        let (name, word) = (name(&mut r), ["Gradient", "levels", ""][r.below(3)]);
        let want = [
            format!("Layer “{name}” with its rasterized style is empty; clear the style or export the flattened composite."),
            format!("Layer “{name}” with its rasterized style starts past the coordinate limit; move it onto the canvas or export the flattened composite."),
            format!("the {word} fill layer “{name}” has no 32-bit PSD record in Doctored; rasterize it, or export Flattened"),
            format!("the layer style on “{name}” would have to be rasterized, which Doctored does not do at 32 bits; export Flattened"),
            format!("the {word} adjustment layer “{name}” has no Photoshop record and is not baked at 32 bits; export Flattened"),
            format!("the layer “{name}” has no 32-bit PSD record in Doctored; export Flattened"),
            format!("the layer “{name}” is a fill layer, which a Grayscale PSD export does not write"),
        ];
        for (which, want) in (0..).zip(want) {
            assert_eq!(live::layer_refusal(which, &name, word), want);
        }
        let (w, h) = (r.next() >> r.below(64), r.next());
        assert_eq!(
            live::oversize_refusal(&name, w, h),
            old::oversize_refusal(&name, w, h)
        );
    }
}

/// A number whose sums and products may saturate.
fn number(r: &mut Random) -> u64 {
    match r.below(12) {
        0 => u64::MAX - r.below(3) as u64,
        1 => r.next(),
        _ => r.next() >> (20 + r.below(44)),
    }
}

#[test]
fn every_plan_is_the_same() {
    let mut r = Random(4165);
    for _ in 0..300_000 {
        let [worst, held, bake, wide, scratch] = std::array::from_fn(|_| number(&mut r));
        let (w, h) = (
            r.next() >> (32 + r.below(32)),
            r.next() >> (32 + r.below(32)),
        );
        let d: u64 = [1, 2, 4][r.below(3)];
        let report = old::PsdExportReport {
            refusal: None,
            losses: Vec::new(),
            observations: Vec::new(),
            layer_count: 1,
            group_count: 0,
            worst_case_bytes: worst,
            bake_scratch_bytes: bake,
            held_bytes: held,
        };
        let row = (3 * d).saturating_mul(w);
        let gray = worst
            .saturating_add(held)
            .saturating_add(w.saturating_mul(h).saturating_mul(8))
            .saturating_add(bake)
            .saturating_add(wide);
        let pixels = w * h;
        let counted = held.saturating_add(pixels.saturating_mul(5 * d));
        let canvas = pixels.checked_mul(28);
        // A Lab save adds its planes or its row to the plan where it once passed them to it: a sum that saturates is one either way.
        let want = [
            report.working_plan(scratch, wide),
            report.working_plan(row.saturating_mul(h), wide),
            report.working_plan(0, wide).saturating_add(row),
            gray,
            gray.saturating_add(worst),
            worst
                .saturating_add(pixels.saturating_mul(68).max(counted))
                .saturating_add(scratch)
                .saturating_add(1024 * 1024),
        ];
        let (got, float) = live::plans([worst, held, bake, wide, scratch, w, h, d]);
        assert_eq!(
            [got[0], got[3], got[4], got[5]],
            [want[0], want[3], want[4], want[5]]
        );
        // The Lab plans have no scratch of their own.
        let (lab, _) = live::plans([worst, held, bake, wide, 0, w, h, d]);
        assert_eq!(lab[1..3], want[1..3]);
        let want = canvas
            .ok_or_else(|| "32-bit PSD export size calculation overflow".to_string())
            .map(|canvas| worst.saturating_add(canvas).saturating_add(wide));
        assert_eq!(float, want);

        let (bytes, units) = (number(&mut r), number(&mut r));
        for large in [false, true] {
            assert_eq!(
                live::spot_bytes(d, units, bytes, w, large),
                old::spot_bytes(d, units, bytes, w, large)
            );
        }
        for (container, its) in CONTAINERS {
            assert_eq!(
                live::composite_scratch(container, (w as u32, h as u32), d),
                old::rgb_composite_scratch(its, w as u32, h as u32, d)
            );
        }
        let (effects, small, ranges) = (bytes >> 1, r.below(4) as u64, [0, 40][r.below(2)]);
        assert_eq!(
            live::style_bytes(effects, small, ranges, false),
            effects + small * 16 + ranges
        );
        assert_eq!(live::style_bytes(effects, 9, 9, true), effects + 88);
    }
}

#[test]
fn the_rule_of_which_files_carry_spot_channels_is_the_same() {
    for mode in 0..4 {
        let (lab, gray) = (mode & 1 != 0, mode & 2 != 0);
        for bytes in [0, 1, 2, 3, 4, u64::MAX] {
            for (container, its) in CONTAINERS {
                assert_eq!(
                    live::spots_written([lab, gray], bytes, Some(container)),
                    old::spots_written_for(lab, gray, bytes, old::SpotFile::Layered(its))
                );
            }
            assert_eq!(
                live::spots_written([lab, gray], bytes, None),
                old::spots_written_for(lab, gray, bytes, old::SpotFile::FlatTiff)
            );
        }
    }
    for planes in (0..70).chain([usize::MAX]) {
        assert_eq!(live::spots_capacity(planes), old::spots_capacity(planes));
    }
}
