//! A typed file's records between their reading and their document: what Blood found of each
//! (`blood/precision_native_read.blood`), what its tables gave it (`blood/precision_native_attach.blood`), and here the adjustments
//! prepared from their descriptions and the layers built, each plane decoded from its span.
use std::sync::Arc;

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::refusable;
use crate::cmyk_adjust_layer::CmykAdjustmentState;
use crate::doc_mask::MaskProperties;
use crate::drdc::Reader;
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::native_stream::Payload;
use crate::precision_adjustment::{AdjustmentAdmission, PrecisionAdjustmentState};
use crate::precision_codec::decode_native_png;
use crate::precision_document::PrecisionDocumentLayer;
use crate::precision_mask::{PrecisionMask, PrecisionPlane};
use crate::style::{BlendIf, LayerStyle};

use super::Record;

/// What the records and the channels read so far add up to, and the tables after them (`Plan` in
/// `blood/precision_native_read.blood`).
#[repr(C)]
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) records: u64,
    pub(crate) scheduled: u64,
    pub(crate) decoded: u64,
    pub(crate) decode_scratch: u64,
    pub(crate) band_scratch: u64,
    pub(crate) names: u64,
    pub(crate) mask_pixels: u64,
    pub(crate) float_raster_pixels: u64,
}

/// A record by its numbers, the places of its texts and planes, and what its tables gave it (`Pending` in
/// `blood/precision_native_read.blood`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Pending {
    pub(crate) record: Record,
    pub(crate) name: usize,
    pub(crate) description: usize,
    pub(crate) mask: [u64; 2],
    pub(crate) pixels: [u64; 2],
    pub(crate) marks: u32,
    pub(crate) blend: u32,
    pub(crate) label: u32,
    pub(crate) locks: u32,
    pub(crate) link: u32,
    pub(crate) reference: [i32; 2],
}

/// The bits of `Record::flags` and of `Pending::marks`.
const VISIBLE: u32 = 1;
const MASKED: u32 = 2;
const MASK_ENABLED: u32 = 4;
const MASK_LINKED: u32 = 8;
const CLIPPED: u32 = 1;
const OUTSIDE: u32 = 2;
const CLOSED: u32 = 4;

const RASTER: u32 = 0;
const PASS_THROUGH: u32 = 2;
const ADJUSTMENT: u32 = 3;

impl Pending {
    fn placed(&self) -> ((i32, i32), (u32, u32)) {
        (self.record.offset.into(), self.record.size.into())
    }

    fn masked(&self) -> Option<((i32, i32), (u32, u32))> {
        let place = (self.record.mask_offset.into(), self.record.mask_size.into());
        (self.record.flags & MASKED != 0).then_some(place)
    }

    /// The size of its mask, if it has one.
    pub(super) fn mask_size(&self) -> Option<(u32, u32)> {
        self.masked().map(|(_, size)| size)
    }

    fn is_raster(&self) -> bool {
        self.record.kind == RASTER
    }

    fn linked(&self) -> bool {
        self.record.flags & MASK_LINKED != 0
    }

    fn outside(&self) -> u8 {
        255 * u8::from(self.marks & OUTSIDE != 0)
    }

    /// What it shows without the warp a WARP table gives it.
    pub(super) fn fallback(&self) -> crate::warp_native::Fallback {
        crate::warp_native::Fallback {
            pixels: self.is_raster().then(|| self.placed()),
            mask: (self.masked()).map(|(at, size)| (at, size, self.linked(), self.outside())),
        }
    }

    /// What it offers the variations of a GVAR table, before its description's tag is known.
    pub(super) fn candidate(&self) -> Option<crate::generated_native::Candidate> {
        self.is_raster()
            .then(|| crate::generated_native::Candidate {
                raster: self.record.size.into(),
                tagged: false,
                mask: self.masked().map(|(at, size)| (size, at)),
            })
    }

    fn mask_properties(&self) -> MaskProperties {
        let mut properties = MaskProperties::at(self.record.mask_offset.into());
        properties.linked = self.linked();
        properties.density = self.record.density;
        properties.feather = self.record.feather;
        properties.outside_coverage = self.outside();
        properties
    }
}

enum Prepared {
    Adjustment(PrecisionAdjustmentState),
    /// A CMYK Levels/Curves record (`cmyk_adjust_layer`), under word 83.
    Cmyk(CmykAdjustmentState),
}

/// What a record has that is no number.
struct Held<'a> {
    name: &'a str,
    /// An adjustment's.
    description: &'a str,
    pixels: Option<Payload<'a>>,
    mask: Option<Payload<'a>>,
    blend_if: Option<BlendIf>,
    style: Option<Arc<LayerStyle>>,
    prepared: Option<Prepared>,
}

/// The records of a file in POSTORDER, children before their group, as its tables know them.
pub(super) struct Records<'a> {
    pub(super) nodes: Vec<Pending>,
    held: Vec<Held<'a>>,
    /// Their indices in the order the file has them in, a group before its children, which its preparation and its building keep.
    order: Vec<usize>,
    roots: usize,
    cmyk: bool,
}

/// The tables a record's value may come from (`MODES` and those after it in `blood/precision_native_attach.blood`).
#[derive(Clone, Copy)]
pub(super) enum Table {
    Modes,
    Outside,
    Clipped,
    BlendIfs,
    Styles,
    Labels,
    Locks,
    Closed,
    References,
}

impl<'a> Records<'a> {
    /// The records of a file whose body starts with `header` (`blood/precision_native_read.blood`), after `words`.
    pub(super) fn read(
        reader: &mut Reader<'a>,
        header: &[u32; 5],
        words: &[u32],
        plan: &mut [Plan; 1],
        job: JobContext<'_>,
    ) -> Result<Self, String> {
        let [.., roots, declared] = *header;
        // The header's check holds them to 1,024.
        let mut nodes = vec![Pending::default(); declared as usize];
        let mut order = vec![0; declared as usize];
        let (takes, []) = reader.lend(|context, cursor, [], refusal| {
            let job = blood::host(&job);
            blood::typed_read_records(
                context, cursor, header, words, plan, &mut nodes, &mut order, job, refusal,
            )
        })?;
        nodes.truncate(plan[0].records as usize);
        order.truncate(nodes.len());
        // Blood has found each to be UTF-8.
        let text = |place: usize| {
            (takes.get(place)).map_or("", |bytes| std::str::from_utf8(bytes).unwrap_or_default())
        };
        let span = |[at, len]: [u64; 2]| (at != u64::MAX).then(|| reader.span(at, len));
        let held = (nodes.iter()).map(|node| Held {
            name: text(node.name),
            description: text(node.description),
            pixels: span(node.pixels),
            mask: span(node.mask),
            blend_if: None,
            style: None,
            prepared: None,
        });
        Ok(Self {
            held: held.collect(),
            nodes,
            order,
            roots: roots as usize,
            cmyk: words.iter().any(crate::cmyk_native::is_word),
        })
    }

    /// Gives each record of `entries` its value from `table`; `form` is the blend modes' word.
    pub(super) fn attach(
        &mut self,
        table: Table,
        entries: impl Iterator<Item = (usize, [u32; 2])>,
        form: u32,
        (width, height): (u32, u32),
    ) -> Result<(), String> {
        let (indices, values): (Vec<_>, Vec<_>) = entries.unzip();
        let (canvas, nodes) = ([width, height], &mut self.nodes);
        refusable(|refusal| {
            blood::typed_attach(
                table as u32,
                &indices,
                &values,
                form,
                &canvas,
                nodes,
                refusal,
            )
        })
        .map(|_| ())
    }

    pub(super) fn set_blend_if(&mut self, index: usize, blend_if: BlendIf) {
        if let Some(held) = self.held.get_mut(index) {
            held.blend_if = Some(blend_if);
        }
    }

    pub(super) fn set_style(&mut self, index: usize, style: Arc<LayerStyle>) {
        if let Some(held) = self.held.get_mut(index) {
            held.style = Some(style);
        }
    }

    /// Whether any record's style, at any depth, answers `test`.
    pub(super) fn any_style(&self, test: impl Fn(&LayerStyle) -> bool) -> bool {
        (self.held.iter()).any(|held| held.style.as_deref().is_some_and(&test))
    }

    /// Whether any record's Blend If does.
    pub(super) fn any_blend_if(&self, test: impl Fn(&BlendIf) -> bool) -> bool {
        (self.held.iter()).any(|held| held.blend_if.as_ref().is_some_and(&test))
    }

    /// Whether any adjustment's description does, groups included; the
    /// reader's twin of `levels_native::precision_any`.
    pub(super) fn any_adjustment(&self, test: fn(&str) -> bool) -> bool {
        (self.nodes.iter().zip(&self.held))
            .any(|(node, held)| node.record.kind == ADJUSTMENT && test(held.description))
    }

    /// The same by a table-less word's predicate (`levels_native`'s 62,
    /// `curves_native`'s 64, `look_native`'s 71). A CMYK adjustment record never carries
    /// one (`cmyk_native`'s module doc), so under a CMYK word each answer is
    /// false and a set 62, 64 or 71 refuses as invalid.
    pub(super) fn any_description(&self, carries: fn(&str) -> bool) -> bool {
        !self.cmyk && self.any_adjustment(carries)
    }

    /// Prepares the adjustments. Unknown operators/evaluations, including hidden records, refuse before
    /// any earlier raster PNG reaches a decoder. `admission` takes the largest one's scratch first.
    pub(super) fn prepare(
        &mut self,
        profile: &Arc<IccProfile>,
        admission: impl FnOnce(u64) -> AdjustmentAdmission,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        let peak = self.largest_preparation(profile, job)?;
        let mut admission = admission(peak);
        admission.next(peak, job)?;
        let order = std::mem::take(&mut self.order);
        let made = self.prepare_next(&mut order.iter(), self.roots, profile, &mut admission, job);
        self.order = order;
        made
    }

    fn preparation(&self, index: usize, profile: &Arc<IccProfile>) -> Result<u64, String> {
        let description = self.held[index].description;
        if self.cmyk {
            return Ok(CmykAdjustmentState::prepare_scratch_bytes(description));
        }
        PrecisionAdjustmentState::prepare_scratch_bytes(description, profile)
    }

    fn largest_preparation(
        &self,
        profile: &Arc<IccProfile>,
        job: JobContext<'_>,
    ) -> Result<u64, String> {
        let mut peak = 0_u64;
        for &index in &self.order {
            job.check()?;
            if self.nodes[index].record.kind == ADJUSTMENT {
                peak = peak.max(self.preparation(index, profile)?);
            }
        }
        Ok(peak)
    }

    /// The next `count` records of `order`, and those in them.
    fn prepare_next(
        &mut self,
        order: &mut std::slice::Iter<'_, usize>,
        count: usize,
        profile: &Arc<IccProfile>,
        admission: &mut AdjustmentAdmission,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        for _ in 0..count {
            job.check()?;
            let index = *order.next().ok_or("unprepared native record")?;
            let Record { kind, length, .. } = self.nodes[index].record;
            match kind {
                RASTER => {}
                ADJUSTMENT => {
                    let bound = self.preparation(index, profile)?;
                    admission.next(bound, job)?;
                    let held = &mut self.held[index];
                    held.prepared = Some(if self.cmyk {
                        let state = CmykAdjustmentState::new(held.description)?;
                        admission.record_bytes(state.retained_bytes(), job)?;
                        Prepared::Cmyk(state)
                    } else {
                        let state = PrecisionAdjustmentState::new(held.description, profile)?;
                        admission.record(&state, job)?;
                        Prepared::Adjustment(state)
                    });
                }
                _ => self.prepare_next(order, length as usize, profile, admission, job)?,
            }
        }
        job.check()
    }

    /// The layers, their planes decoded; `float` is whether a raster's payload is RAW f32.
    pub(super) fn materialize(
        mut self,
        profile: &Arc<IccProfile>,
        float: bool,
        job: JobContext<'_>,
    ) -> Result<Vec<PrecisionDocumentLayer>, String> {
        let order = std::mem::take(&mut self.order);
        let (roots, mut completed) = (self.roots, 0);
        self.materialize_next(
            &mut order.iter(),
            roots,
            profile,
            job,
            &mut completed,
            float,
        )
    }

    fn materialize_next(
        &mut self,
        order: &mut std::slice::Iter<'_, usize>,
        count: usize,
        profile: &Arc<IccProfile>,
        job: JobContext<'_>,
        completed: &mut usize,
        float: bool,
    ) -> Result<Vec<PrecisionDocumentLayer>, String> {
        let total = self.nodes.len();
        let mut layers = Vec::with_capacity(count);
        for _ in 0..count {
            job.check()?;
            let index = *order.next().ok_or("unprepared native record")?;
            let node = self.nodes[index];
            let Record { kind, opacity, .. } = node.record;
            let visible = node.record.flags & VISIBLE != 0;
            let name = self.held[index].name;
            let mut layer = match kind {
                RASTER => {
                    let job = job.range(
                        *completed as f64 / total as f64,
                        (*completed + 1) as f64 / total as f64,
                    );
                    self.raster(index, profile, float, job)?
                }
                ADJUSTMENT => match self.held[index].prepared.take() {
                    Some(Prepared::Adjustment(state)) => {
                        PrecisionDocumentLayer::prepared_adjustment(name, state, opacity, visible)?
                    }
                    Some(Prepared::Cmyk(state)) => {
                        PrecisionDocumentLayer::cmyk_adjustment(name, state, opacity, visible)?
                    }
                    None => return Err("unprepared native adjustment".into()),
                },
                _ => {
                    let count = node.record.length as usize;
                    let children =
                        self.materialize_next(order, count, profile, job, completed, float)?;
                    if kind == PASS_THROUGH {
                        PrecisionDocumentLayer::pass_through(name, children, opacity, visible)?
                    } else {
                        PrecisionDocumentLayer::isolated_normal(name, children, opacity, visible)?
                    }
                }
            };
            let held = &mut self.held[index];
            layer.blend_mode = BlendMode::from_c(node.blend as i32).unwrap_or(BlendMode::Normal);
            layer.clipped = node.marks & CLIPPED != 0;
            layer.blend_if = held.blend_if;
            layer.style = held.style.take();
            layer.label = node.label as u8;
            layer.reference = node.reference.into();
            layer.locks = node.locks;
            layer.link = node.link;
            layer.open = node.marks & CLOSED == 0;
            if let (Some(data), Some(size)) = (&held.mask, node.mask_size()) {
                let enabled = node.record.flags & MASK_ENABLED != 0;
                let plane = plane(data, size, job)?;
                layer.mask = Some(PrecisionMask::new(plane, node.mask_properties(), enabled)?);
            }
            layers.push(layer);
            *completed += 1;
            job.report(*completed as f64 / total as f64, 6)?;
        }
        Ok(layers)
    }

    fn raster(
        &self,
        index: usize,
        profile: &Arc<IccProfile>,
        float: bool,
        job: JobContext<'_>,
    ) -> Result<PrecisionDocumentLayer, String> {
        let (node, held) = (&self.nodes[index].record, &self.held[index]);
        let (name, opacity) = (held.name, node.opacity);
        let visible = node.flags & VISIBLE != 0;
        let (offset, size) = self.nodes[index].placed();
        let data = held.pixels.as_ref().ok_or("native raster has no pixels")?;
        if self.cmyk {
            let image = crate::cmyk_native::decode_raster(data, size, job)?;
            return PrecisionDocumentLayer::raster_cmyk(name, image, offset, opacity, visible);
        }
        if float {
            // `raster_float` is the ONE F32 leaf constructor; the
            // storage gate itself lives in `PrecisionDocument::build`.
            let image = crate::float_native::decode_raster(data, size, profile.clone(), job)?;
            return PrecisionDocumentLayer::raster_float(name, image, offset, opacity, visible);
        }
        let image = decode_native_png(data, size, profile.clone(), job)?;
        PrecisionDocumentLayer::raster(name, image, offset, opacity, visible)
    }
}

/// The bytes of a mask or channel span converted per read: 64 KiB, so a
/// plane read from a file holds one block beside its samples.
const PLANE_BLOCK_BYTES: usize = 64 * 1024;
pub(super) fn plane(
    data: &Payload<'_>,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<PrecisionPlane, String> {
    let length = data.len() as usize;
    let mut values = crate::precision_image::reserved_vec(length / 2)?;
    let mut convert = |first: usize, bytes: &[u8]| {
        for (i, bytes) in bytes.as_chunks::<2>().0.iter().enumerate() {
            job.every(first + i)?;
            values.push(u16::from_le_bytes([bytes[0], bytes[1]]));
        }
        Ok::<(), String>(())
    };
    match data {
        Payload::Bytes(bytes) => convert(0, bytes)?,
        Payload::File { .. } => {
            let mut block = vec![0_u8; PLANE_BLOCK_BYTES.min(length)];
            let mut at = 0;
            while at < length {
                let part = &mut block[..PLANE_BLOCK_BYTES.min(length - at)];
                data.read_at(at as u64, part)?;
                convert(at / 2, part)?;
                at += part.len();
            }
        }
    }
    job.check()?;
    PrecisionPlane::adopt(dimensions.0, dimensions.1, values)
}
