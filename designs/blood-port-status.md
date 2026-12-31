# Blood port: status

An experiment on the branch `blood-port`: all of Doctored's own Rust (the core and `mcp-proxy`) moves
to Blood, from the inside out. Third-party format libraries stay in Rust behind one wrapper crate.
Nothing from it ships in a release. Rules: `blood/CLAUDE.md`.

## Decisions in force

- Phases 0 to 2 are approved; each ends with a go or no-go from the owner, and the phases after the
  pilot are decided on its results.
- The app, `doctored_core.h` and the `dr_*` functions do not change.
- Pixels match bit for bit, with two exceptions. Any NaN equals any other: which NaN an operation on two
  answers is the compiler's choice, Rust's own varies with the optimization level, and no document
  stores one. And where the input pixel already holds a NaN, a NaN may differ from a number when only the
  NaN's bit pattern decided it; a new case of that is reported to the owner.
- Code is ported as it stands, not rewritten, and there is no speed limit on this branch.
- Each phase is committed and pushed when `make gate` passes.
- `main` is merged in weekly. `publish.yml` does not install Blood, so the branch is never pushed to
  `publish`.

## Phases

0. Prove the boundary (below).
1. Port `mcp-proxy`.
2. Pilot kernels: Blood's pixel buffer types, then `blend.rs`, `adjust_levels.rs` and `poisson.rs`.
   The main decision point.
3. The remaining kernels, by family.
4. Doctored's own formats (ICC, metadata, DRDC, PSD, TIFF) and the `psd` crate; 4b, the codec wrapper.
5. Document state, tile storage first.
6. The exports, jobs and the agent server.
7. The tests, then removal of the Rust core and `mcp-proxy`.

## Phase 0

- The Blood archive links into the core through `core/build.rs`. One live kernel, `brush_overlay`
  (the 8-bit Pencil's overlay), runs in Blood, with the same pixels as the Rust it replaced.
- Built and tested: `make gate`, and the Pencil and brush-dynamics drives on the Release app.
- `core/tests/blood_boundary.rs` holds the boundary: traps, NULLs, threads, callbacks, cancellation.
- Kernel time against Rust on an M-series Mac, 12 million samples, best of 15: one ink 1.00, with a
  selection 1.17, coloured 1.10.

## Phase 1

- `doctored-mcp` is a Blood program (`mcp-proxy/`); the black-box suite that judged the Rust one now
  builds and drives it, unchanged but for its `open` arguments test, now in Blood.
- Against the Rust helper on 124 unusual inputs and broken replies, the answers match except: the
  wording after "is not JSON"; an integer past 64 bits keeps its digits (Rust made it a float); and
  two inputs Rust refused are forwarded, a number past f64's range as written and a lone surrogate
  escape as U+FFFD.
- An environment entry that is not UTF-8 is not passed on to a launched instance.

## Phase 2

- `blend.rs`, `adjust_levels.rs` and `poisson.rs` run in Blood, with the toe Levels shares with Color
  Balance. Rust keeps what the rest of the core reads as Rust: `BlendMode`, the luma constants, the
  JSON of a Levels and `Region`.
- `core/tests/blood_{blend,levels,poisson}.rs` hold each to the Rust it replaced: values, checkpoint
  counts, cancels and errors.
- `blood/pixels.blood` has the pixel types. These three kernels borrow every pixel, so its owned
  `Image` is first used in Phase 3.
- `powf`, `pow`, `exp2` and `cosf` are the system's (`blood/libm.blood`). Blood's own differ from them
  in the last bit.
- Built and tested: `make gate`, and the retouch, spot-heal type and native adjustment drives on the
  Release app.
- Time against Rust on an M-series Mac, best of 9. A kernel that takes the whole buffer keeps pace:
  compositing 1 MP 1.00 to 1.15, a million-unknown heal 1.08. One called for each pixel pays for the
  crossing, about 14 ns: compositing 2.0 to 6.4, Levels 2.1 (16-bit) and 3.5 (8-bit). Those crossings
  go when the loops around them are ported.

## Phase 3

By family, each batch gated, committed and pushed on its own: 222 kernel modules
(`KERNEL_MODULES` in `scripts/check_layers.py` at the start), of which 184 are ported (eighteen
of them, `adjust_bw8`, `vibrance_law`, `feature_points`, `align_distortion_pair`, `sampling_dehaze`,
`stack_moments`, `matting_laplacian`, `matting_samples`, `puppet_cholesky`, `inpaint_exemplar`,
`patchmatch_nnf`, `edge_trace_corridor`, `edge_trace_cost`, `artwork_pair_sweep`, `path_fit`, `style_aa_band`,
`style_noise` and `style_texture`, are Blood alone).

- 3a, compositing: `blend_float`, `lab_blend`, `blend_fill`, `fade`, `opacity_byte`, `clip_unit`,
  `cmyk_composite`, `spot_overprint`. No Blood kernel calls Rust back for a blend function now.
  Tested: `core/tests/blood_composite.rs`, `make gate`, and the spot-channel, CMYK adjust and
  retouch, Fade, per-channel Blend If and Lab drives on the Release app (Lab without the three
  checks that need the model fixtures).
- 3b, adjustments: `adjust_color`, `adjust_color_balance`, `adjust_mix`, `adjust_hue_saturation`,
  `adjust_replace_color`, `adjust_tone`, `adjust_white_balance`, `adjust_bw8`, `vibrance_law`, `oklab`
  and the pixel helpers of `adjust_math`. An op's JSON is still read in Rust.
  Tested: `core/tests/blood_adjust.rs`, `make gate`, and the native adjustment, CMYK adjust and
  adjustment style drives on the Release app. The Develop filter and RAW local tone drives did not
  run (their photo and camera fixtures were absent), so only the Rust suite covers those two.
- 3c, brush: `brush_colour`, `brush_dual`, `brush_dynamics`, `brush_texture`, `paint_mode`,
  `retouch_brush`, `retouch_coverage`, `retouch_encoding`, `retouch_smudge`. What they call came with
  them, each still one implementation behind its Rust module: `brush_coverage`'s geometry, field and
  quantization, `rng`, `adjust_curves`' spline, `sampling_gaussian`'s taps, `pattern_tile`'s samplers,
  `layer_rect`'s row scan, and the ellipse and segment distance of `raw_local_coverage` and
  `artwork_coverage`. Still Rust: `pattern_tile`'s levels, the Gaussian's passes, and the Sponge's
  two Vibrance targets through a document's profile (`adjust_vibrance`, `display_encoding`).
  A kernel can now report progress (`JobContext.report`). Tested: `core/tests/blood_brush.rs`,
  `core/tests/blood_retouch.rs`, `make gate`, and the brush dynamics, Pencil and presets, CMYK
  retouch, retouch options, v1 retouch, coverage rect, spot-heal type, Background Eraser, Behind and
  Clear, Pattern Overlay and pattern fill layer drives on the Release app.
  The Art History drive did not run (its take's receipt was absent), so only the Rust suite covers it.
  Time against Rust, best of 7: a stroke 1.2, Smudge 1.1 to 1.3, Blur and Sharpen 1.3 to 1.4, the
  Sponge 1.6. One draw of `rng` or one `CoveragePlane` read from Rust costs about 5 ns more, so noise,
  clouds and PatchMatch are slower until they are ported.
- 3d, align: `lens_model`, `puppet_mesh`, `align_vignette`, `align_distortion`, `align_distortion_match`,
  `align_distortion_pair`, `align_projection`, `feature_points`, `feature_register`. What stays Rust in
  them: every walk that reads a document through a closure (the two fits' samples and patches, the mesh's
  opaque pixels), a profile's and the mesh options' JSON, the memory plans, and the mesh mask's offset,
  which is `doc_select`'s. The three walks go with Phase 5. The resample through a projection is
  `puppet_render`'s (3j).
  Tested: `core/tests/blood_lens.rs`, `core/tests/blood_align.rs`, `make gate`, and the stack align,
  stack projection, stack reach, Merge Panorama, Auto-Blend panorama, Lens Correction, Puppet Warp and
  Perspective Warp drives on the Release app. The Lensfun and float RAW drives, and the real-photograph
  cases of the stack drives, did not run (their fixtures were absent), so only the Rust suite covers a
  Lensfun profile and the RAW lens map.
  Time against Rust, best of 7: a registration 1.1, the vignette fit 1.1, the distortion fit 1.15, a
  6-megapixel mask's mesh 1.05. One crossing a pixel: a vignette's stops
  17 against 5, `radial_map` 11 against 1.
- 3e, sampling: `filter_kernels`' combine steps and range, `sampling`, `sampling_walk`, `sampling_linear`,
  `sampling_box`, `sampling_rank`, the Gaussians (`sampling_gaussian`, `sampling_gaussian_fast`,
  `gaussian_blur_filter`, `gaussian_plane`, `plane_blur`), `sampling_disc`, `sampling_radial`,
  `sampling_motion`, `sampling_offset`, `plane_scale_offset`, `plane_swatch`, `layer_detail` and
  `thumbnail_reduce`. With them, what they call: `doc_transform`'s inverse map, `doc_plane`'s table blend,
  `style_plane_ops`' three blur numbers, `sampling_denoise`'s `applied_in`.
  Still Rust in them: the memory and work plans (Radial Blur's work is Blood's), the `image` crate's resizes and blur, a document's transfer tables (so `layer_detail`'s
  decoded form and the linear-light taps' decode and encode), and `warp_into`'s field.
  None of them ran on more than one thread, so none is split here.
  For later batches: a Blood kernel calls these with a closure over its own pixels and buffers it lends
  (`blood/CLAUDE.md`, "A kernel reads through a closure"). The walks hand out batches of taps, so a Rust closure
  of `map_into` that keeps state from `map` to `write` keeps it for a row's pixels (`liquify` does).
  Tested: `core/tests/blood_{gaussian,sampling,spatial}.rs` in `suite_blood`, `make gate`, and
  on the Release app the Gaussian Blur, Smart Sharpen, Liquify, Lens Correction, Puppet and Perspective
  Warp, Warp Text, persisted warp, Frequency Separation, linear-light, float plane, canvas size, straighten,
  rotation, retouch, stack mode, Auto-Blend, Focus Area, CMYK filter, Grayscale and Lab drives (Lab without its fixture checks). Presence,
  v1 cleanup, 9F, CMYK geometry, 12F-1b and 11F each fail at a check the all-Rust app fails too. The Develop
  filter and Depth Blur drives did not run (their fixtures were absent).
  Time against Rust, best of 3 to 7 on 1.5 megapixels: the recursive Gaussian 0.9, the box and the
  thumbnail box 1.05, the fitted blur, the FIR, the feather and the disc 1.1 to 1.3, the median, the
  radial and motion blurs and the transforms 1.9 to 2.5, a mask's multiresolution blur 3.7, the separable
  resize 4 to 5 (it polls at each pixel's first tap, a crossing each). One crossing a pixel: a combine
  step 16 ns against 3, an exact bilinear sample 17 against 1.5.
- 3f, detail: `sampling_denoise`, `sampling_surface`, `sampling_dehaze`, `sampling_presence`,
  `sampling_smart_sharpen`, `sampling_develop_filter`, `sampling_lens`, `lens_interp`, `lens_db`,
  `local_detail`, `raw_local_tone`, `raw_local_range`, and the choice of neighbourhood and of Gaussian that 3e
  left. With them, what they call: `adjust_guide`, `lab.rs`'s two Lab conversions, `sigma_for_size` and
  `visible_range`.
  Still Rust in them: the plans; the order of the stages of Presence, Smart Sharpen, a local's detail and the
  Develop Filter, since each stage borrows its memory for itself; the building of the Develop Filter's ops by
  their own `parse`; a caller's own vignette gain, which Blood asks for a row at a time; a base profile's way
  to XYZ; and the text: requests, refusals, adjustment descriptions, the Lensfun database with its words and
  mounts (Blood ranks on their counts).
  None of them ran on more than one thread. For later batches: `presence_base` is also Local Adaptation's base,
  `BoxStream` is the ring Focus Stack and the bevels can use, and `adjust_guide` can be read or built from Blood.
  Tested: `core/tests/blood_{detail,develop}.rs` in `suite_blood`, `make gate`, and on the Release app
  the Smart Sharpen, Lens Correction (without its RAW survey), regional guide, CMYK filter, Grayscale, Lab,
  float plane, Fade, linear-light and typed adjustment drives (Lab without its fixture checks). Presence, HDR
  Toning, v1 cleanup, 9F and 11F each fail at a check the all-Rust app fails too, 11F also at one that needs a
  photo. The Develop Filter, Lensfun, RAW local tone and RAW Presence drives did not run (their fixtures were
  absent), so the parity tests and the Rust suite cover those.
  Time against Rust, best of 4 on 1.5 megapixels: Presence 0.6, Smart Sharpen 0.7 (Gaussian), 1.2 (Motion) and
  1.7 (Lens), the denoise 0.9 to 1.0, Lens Correction 0.9, the Develop Filter with every control 0.9, Surface
  Blur 1.35. One crossing a pixel: the guide read at each pixel 2 to 4 times the Rust, a RAW local's range 2.6,
  Lab 3.2.
- 3g, ops: `ops`, `ops_filters`, `ops_photographic`, `ops_spatial` (its `Frame` too, which Offset and Radial Blur now
  take as it is), `depth_blur`, `render_clouds`, `liquify`, `reference_point`, `edge_refine`. With them, what they call:
  `doc_select`'s distance field and `style_composite`'s premultiplied mix.
  Still Rust in them: the turns, flips, crop and resize of the `image` crate, and so the turned tile; the plans, the
  parsing and the wording; which plane a spatial filter runs, since each kernel's own module lends its memory;
  Liquify's nodes and its loop over the strokes, which refuses between two; the order of Depth Blur's stages; and a
  document's transfer: Liquify's linear light, and Depth Blur's display encoding at 32 bits, a row at a time.
  Byte noise and clouds draw whole in Blood; the 16- and 32-bit noise draws a pixel's three at once, since its loop
  is a document's. None of them ran on more than one thread.
  For later batches: `doc_select.signed_distance` takes a row's membership (matting and the style's anti-aliased band
  read it through Rust still), `edge_refine.refine` a guide a row at a time, `ops_filters.sobel_gradient` nine samples, `ops_photographic.stored` is the filters' way to
  8- and 16-bit codes, and `source.recolour` a document's transfer.
  Tested: `core/tests/blood_{ops,refine,liquify}.rs` in `suite_blood`, `make gate`, and on the Release app the
  Liquify, linear-light warp, Lens Correction, CMYK filter, CMYK selection, float plane, pattern fill layer, Smart
  Sharpen, typed refinement, Indexed, argument, Grayscale and Lab drives (Lab without its fixture checks). CMYK
  geometry (before its Liquify), v1 cleanup, 9F and 11F each fail at a check the all-Rust app fails too; 11F's gates
  after it pass, the float filters and Select and Mask among them. The Depth Blur and v1 selection drives did not run
  (their fixtures were absent), so the parity tests and the Rust suite cover Depth Blur.
  Time against Rust, best of 5 on 1.5 megapixels: Emboss 0.5, the relief plane 0.75, Liquify's render 0.8, the edge
  stage 0.9, Depth Blur 0.85 to 1.05, a stroke, Box Blur, Clouds and the distance field 1.1 to 1.15, Add Grain 1.25,
  Levels and byte Pixelate 1.3, byte noise 1.4, Threshold 1.8, Posterize and 32-bit Pixelate 2.5, Hue Rotate, Sepia
  and Adjust 4 to 5 (Rust runs those several channels at a time; each is under 10 ms). One crossing a pixel: a spatial
  combine step 17 ns against 3, a pixel's noise 7 against 1.
- 3h, HDR and stacks: `equalize`, `hdr_toning`, `hdr_local_adaptation`, `hdr_transfer`, `merge_hdr`,
  `focus_stack`, `focus_area`, `stack_stat`, `stack_moments`, `graph_cut`, `panorama_gain`, `panorama_seam`,
  `gradient_field`, `style_stroke_distance`. With them, what they call: the Reinhard curve of
  `float_document`, `doc_select`'s coverage byte, `style_plane_ops`' product of two planes and
  `selection_quick`'s hole fill (its other stages are 3i's).
  Still Rust in them: requests, refusals and plans; the order of the stages of Local Adaptation, Focus Area
  and the seams, each lent its planes; a document's forward curve, asked for a run at a time; the gathering of
  a stack's rows from tiles; and which gradient styles are Classic.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  For later batches: a stack's member rows are one buffer now, one row after another; the stops of a gradient
  cross as `FieldStop`s, at most four channels each, and Blood callers give `smooth_color` a closure;
  `chamfer_distance_to_inside`, `contour_distance` and the bands are ready for the styles;
  `selection_quick.fill_holes` takes the alphas as a closure in Blood and as a plane from Rust.
  Tested: `core/tests/blood_{tone,stacks,panorama,field}.rs` in `suite_blood`, `make gate`, and on the Release
  app the Merge to HDR (without its camera RAW case), Focus Area, Auto-Blend, Auto-Blend panorama, Merge
  Panorama, stack mode, Gradient Map, gradient library, Magic Eraser, Behind and Clear, stacked effects,
  adjustment style, routed style, bounded stroke, CMYK retouch, edit, select and filter, Indexed, Bitmap,
  Grayscale and Lab drives (Lab without its fixture checks). HDR Toning, Stroke fill, gradient fill PSD, CMYK
  geometry and 11F each fail at a check the all-Rust app fails too. The HDR photo and v1 selection drives did
  not run (their fixtures were absent), so the parity tests and the Rust suite cover the PQ and HLG transfers
  and Quick Selection's hole fill.
  Time against Rust, best of 5 on 1.5 megapixels: a stack's median 0.4, its entropy 0.6, the cut 0.75, a merge
  0.9, the sharpness and the seams 0.95, Local Adaptation, the gains and Highlight Compression 1.0 to 1.05,
  Exposure and Gamma 1.15, a stack's kurtosis 1.2, Equalize Histogram 1.3, the chamfer 1.35, Focus Area 1.5,
  the exposure estimate 1.75. One crossing a pixel: a stop's colour 20 ns against 6, a map's ramp 35 against
  5, a PQ sample 48 against 12, a band's alpha 5 against under 1.
- 3i, matting: `matting_laplacian`, `matting_samples`, `bayesian_color`, `bayesian_matting`, `closed_form_matting`,
  `sampled_matting`, `tiled_soft_matting`, `trimap_strokes`, `foreground_protection`, `foreground_solve`,
  `unpremultiply`, `mask_grow`, `model_mask`, `color_range_band`.
  Still Rust in them: requests, JSON, refusals, budgets and reservations; the loop over the tiles, since each solve
  reserves for itself; the bands' names; and Content-Aware Fill's source rectangles (its brushes are
  `trimap_strokes`' segments, stamped whole in Blood).
  None of them ran on more than one thread. No difference from Rust is excused in these.
  For later batches: `closed_form_matting.normalized` checks a color, `matting_samples` indexes any samples no two
  of which share a place, `color_range_band.ramp` is ready for `selection_quick` and the Lab selections, and
  `mask_grow`'s kernels are generic over the sample.
  Tested: `core/tests/blood_{matting,masks}.rs` in `suite_blood` (the system's rows, the solution before it is a byte,
  a pixel's relaxation and every estimate in binary64), `make gate`, and on
  the Release app the Color Range, Crop fill, content-aware workflow and lifecycle, typed refinement, basic refinement,
  native scalar, mask foundation, masks and fills, Content-Aware retouch, retouch geometry, blur and wand, TIFF pages,
  CMYK select and retouch, Bitmap, Indexed, Grayscale and Lab drives (Lab without its fixture checks). Duotone, 11D and
  v1 formats each fail at a check the all-Rust app fails too. The model selection, sky, v1 selection, CMYK files and
  assisted annotation drives did not run (their fixtures were absent), and no drive reaches the experimental solvers, so
  the parity tests and the Rust suite cover those and a model's mask.
  Time against Rust, best of 5: the Bayesian matte 0.5, the sampled one 0.75, strokes 0.8, the protection 1.0, the
  closed form 1.15, the foreground's colors 1.6, a model's mask 2.9. One crossing a pixel: an unpremultiplied
  pixel 6 ns against 1.5, a band's coverage 16 against 12, a ramp or a mask's `holds` 5 to 6 against 1.
- 3i-2, selections, sky, Lab: `selection_quick`, `background_eraser`, `sky_decontaminate`, `sky_group`, `sky_harmonize`,
  `lab_select`, `lab_stack`, `lab_tone`, `lab_encode`. With them, what they call: the wand's flood and reference
  (`selection_region`), the keys, the range and Similar's trim (`selection_similar`), `ops_stats`' box mean,
  `icc_lut`'s Lab and XYZ pair and `precision_quantize`'s nearest byte.
  Still Rust in them: requests, JSON, refusals, plans and names; the placing of a layer's rows under the eraser, which
  reads a document; the sky mask's refine (`precision_selection_refine`) and the order of the sky's stages; and an
  adjustment's kernel, its channel stages and its conversions, closures that `lab_tone` is cut at.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  For later batches: `selection_region.flood` asks its `admit` for a list of places (a pixel's neighbours, or 4,096 in
  a row), `source.codes8` and `codes16` read a document's stored samples at such a list, `icc_lut.blood` is the ICC
  side's pair (`lab.blood` is the editing kernels'), and `sky_harmonize.SkyPlacement` reads a placed picture.
  Tested: `core/tests/blood_{selections,lab,sky}.rs` in `suite_blood` (a growth's claims in order, and in binary64 the
  eraser's field, the sky's sums, reads and solves), `make gate`, and on the Release
  app the Background Eraser, Magic Eraser, blur and wand, Color Range, native scalar, bounded selection, typed
  refinement, Focus Area, stack align, Auto-Blend, Auto-Blend panorama, Merge Panorama, CMYK select, retouch and colour,
  Behind and Clear, float plane, precision conversion, export depth, proof preset, spot channel, TIFF pages, Indexed,
  Bitmap, Grayscale and Lab drives (Lab without its fixture checks). Duotone, PSD exchange, v1 cleanup and 11F each fail
  at a check the all-Rust app fails too; 11F's gates after it pass. The sky, v1 selection, CMYK files and Phase 6 drives
  did not run (their fixtures were absent), so the parity tests and the Rust suite cover Sky Replacement.
  Time against Rust, best of 5 on 1.5 megapixels: Quick Selection 0.4 (smoothed) and 0.7, the eraser 1.0, a TIFF's
  samples 1.2, Sky Replacement 1.2, Grow and the wand 1.5 to 1.85, a coverage on another grid 3.2 (3 ms). One crossing
  a pixel: a nearest byte 5 ns against under 1, a stored Lab code 5 against 1, the ICC pair 14 against 1, a Lab
  adjustment's form 19 against 1, a Lab vignette 27 against 13.
- 3j, warp: `puppet_cholesky`, `puppet_arap`, `puppet_render`, `perspective_plane`, `perspective_mesh`,
  `perspective_warp`, `perspective_crop`, `crop_background`, `trim_bounds`. With them, what they call: the homography
  solve, its inverse and determinant (`doc_perspective`), `doc_transform`'s affine map and `style`'s mean scale of a quad.
  Still Rust in them: requests, JSON, refusals and plans; the order of Perspective Warp's stages with their admission;
  the finished mesh, pose, layout and map; the factor's values, allocated between a solve's two parts since that may
  fail; and `window_fits`, which is two of the document's own limits.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  An inverse map is now a whole walk in Blood, one export for each kind (`render_pose`, `render_projection`), so a render
  crosses for its samples alone.
  For later batches: `doc_perspective.solve_rect_to_quad` and `doc_transform.Affine` are ready for the geometry planners,
  `puppet_arap.root` is the union-find, `sampling::walk_into` runs a walk whose map Blood knows, and `source.inks`
  reads a CMYK row.
  Tested: `core/tests/blood_{puppet,perspective}.rs` in `suite_blood` (the factor, the solution and its steps, the maps, the
  meshes and a render's sums in binary64), `make gate`, and on the Release
  app the Puppet Warp, Perspective Warp, stack align, stack projection, stack reach, Merge Panorama, straighten, canvas
  size, Crop fill, action, linear-light warp, Warp Text, persisted warp, masks and fills, reference point, 8E, 12E and 12F
  geometry, retouch, Lens Correction, pixel-art, Indexed, Bitmap, Grayscale and Lab drives (the stack drives without their
  photographs, Lab without its fixture checks). Duotone, CMYK geometry (before its crop and its warps) and 12F-1b each
  fail at a check the all-Rust app fails too, so the parity tests and the Rust suite cover the CMYK forms.
  Time against Rust, best of 5 on 1.5 megapixels: a render through a pose or a projection 1.1, the solve at 3,000
  vertices 1.15, a preview 0.85, a pad 1.05, a map's buckets 1.4 (0.1 ms), Trim 3.8 (1.3 ms).
- 3k, fill and heal: `heal_components`, `inpaint_sample`, `inpaint_exemplar`, `inpaint_em`, `patchmatch`,
  `patchmatch_nnf`, `spot_heal_type`, `remove_model`, `gen_fill`, `gen_variations`, `fill_align_box`. With them, what
  they call: `doc_select`'s contour offset and a byte mask's distance, and `layer_rect`'s bounds of a plane.
  A component's fill is one call (`inpaint_em.inpaint_plane`), so PatchMatch's draws no longer cross.
  Still Rust in them: requests, refusals' sentences, plans, caps and sizes; the PNG codec of a stored picture
  (`gen_variations` gives Blood its header alone); Generative Expand's `65535 − alpha`, one subtraction in a document's
  loop; and the reading of a plate's rows, which may refuse.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  The component walk hands each component over as it ends, so the longest one's list is held twice for that moment: with
  the two planes, the 10 bytes a canvas pixel the plans charge.
  For later batches: a level's colours lie beside its masks (`patchmatch.masks`), `doc_select.offset_contour` takes its
  working memory, `layer_rect.nonzero_rect` a row of flags, and `float.next_up64` is Rust's.
  Tested: `core/tests/blood_{fill,heal,generate}.rs` in `suite_blood` (every target's offset and distance and where its
  stream stands after each sweep, every vote, the starts, the front's priorities, and in binary64 the repeat guard, the
  trend, an offset's score and the native mean), `make gate`, and on the Release app the spot-heal type, v1 retouch,
  Content-Aware workflow and lifecycle, 9D, Crop fill, Generative Fill, retouch geometry, retouch options, coverage rect,
  masks and fills, CMYK retouch, 16-bit editing, straighten, stroke refusal, argument, Indexed, Bitmap, Grayscale and Lab
  drives (Lab without its fixture checks). Duotone, v1 cleanup, gradient fill PSD and 11F each fail at a check the all-Rust
  app fails too; 11F's healing gate and the others after that one pass. The Remove tool's Model drive did not run (its
  model was absent), so the parity tests and the Rust suite cover `remove_model`.
  Time against Rust, best of 5: a byte fill 1.6, a native one 1.4, a lifted one 1.7, Proximity Match and Create Texture
  1.05, the component walk 1.0, its bound 1.7, a component's window 2.8 (5 ms on 1.5 megapixels), the native mean 1.25,
  a provider's picture 1.4 to 2, the covered rect 3.4 (1 ms). One crossing a pixel: a model's fill 21 ns against 5, its
  composite 11 against 4.
- 3k-2, edges, Art History, neural planes: `edge_map`, `edge_trace`, `edge_trace_corridor`, `edge_trace_cost`,
  `art_history_stroke`, `neural_tiling`, `neural_colorize`. With them, what they call: `icc_transform`'s matrix back from the
  PCS and `lab`'s way to an sRGB colour.
  A trace is one call; an edge map's memory is allocated whole with the map, as pages nothing has touched, and lent.
  Still Rust in them: requests, refusals' sentences, caps, plans and buffer sizes; the map's lock; the loop over Art History's
  strokes, whose field may fail to allocate; and a profile's curves and encoder, asked for a row at a time.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  For later batches: `source.pcs` and `source.encoded` take a run of pixels through a document's profile and back,
  `icc_lut.pcs_to_linear` applies a matrix's rows, `art_history_stroke.paint_stroke` hands its composite each pixel's index.
  Tested: `core/tests/blood_{edges,art_history,neural}.rs` in `suite_blood` (every entry a trace's queue gave up in its order,
  the costs and predecessors, what a map holds after each trace, each stroke's path, and in binary64 the unit costs, a
  tensor's heading, the adjusted plane and a colour before its encoder), `make gate`, and on the Release app the Magnetic
  Lasso, Lab and Grayscale (Art History strokes among them), Bitmap, Indexed, spot channel, CMYK retouch and argument drives
  (Lab without its fixture checks). 11F fails at a check the all-Rust app fails too; its gates after that one pass, the
  Magnetic Lasso's among them. The Art History, Colorize and neural filter drives did not run (their take's receipt and their
  models were absent), so the parity tests and the Rust suite cover those.
  Time against Rust, best of 5 to 7: a trace 0.8 and, through a warm map, 1.3 (12 ms at the budget, inside its frame),
  Art History's strokes 0.55 and their painting 1.35, Colorize 1.05, its adjusted plane 1.4 and its input 2.3, a tile's stitch
  1.9 and its input 3 (under 1 ms).
- 3l, paths: `path_geometry`, `path_flatten`, `path_edit`, `path_fit`, `path_trace`, `path_along`, `outline_envelope`,
  `outline_map`, `artwork_ops_coverage`, `artwork_pair_sweep`, `artwork_window`, `landmark_region`, `vector_mask_combine`.
  With them, what they call: `artwork_coverage`'s outline and scan, and `style_json`'s quantizer. The scan's full-scan
  reference moved to `core/tests/common/artwork_coverage_oracle.rs`, with the Rust it shares.
  Still Rust in them: JSON, names, refusals' sentences, caps, plans and planes; a map given as a closure (its points cross
  at once to be stored); and two sorts, an outline's edges by top and a row's loops by left end: `sort_unstable_by`'s order
  of equal keys decides the clusters, their charge and their checkpoints, so Blood asks Rust for it (`Source.sort_tops`,
  `sort_extents`) until Phase 7.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  For later batches: a shape crosses as `path_geometry::Records`, `path_geometry.coverage` fills a shape into a lent
  plane, `blood_host::Lists` takes results of unknown length, `style_json.q4` is the quantizer.
  Tested: `core/tests/blood_{coverage,paths,path_trace,outlines}.rs` in the new `suite_blood_2` (edges, breakpoints,
  crossings, accumulated areas, contours, fitted anchors, frames and maps in binary64), `make gate`, and on the Release app
  the paths, path combine, path shape layer and outline, held operations, Text on a Path, Warp Text, bounded artwork, CMYK
  artwork, channels and export, masks and fills, 8E, 9E, 12E, 12F and 12H geometry, font, action, 16-bit, float, Indexed, Bitmap,
  Grayscale and Lab drives (Lab without its fixture checks). PSD exchange (its AUTHORED case, word for word), Duotone and
  11F (F36; its other gates pass) each fail at a check the all-Rust app fails too.
  Time against Rust, best of 6: a shape's coverage 1.8 (71 ms for 300 curved subpaths on 1.5 megapixels), with held
  operations 2.0, a landmark region 1.35, a trace 0.95, a flattening 0.9, Warp Text's map 0.7, a hit 1.9 (14 µs). One
  crossing a pixel: a component window's index 5.6 ns against 0.4.
- 3m, style planes: `style_plane_ops` (the rest), `style_aa_band`, `style_matte`, `style_noise`, `style_texture`,
  `style_contour`, `style_gradient`, `style_glow_gradient`, `style_stroke_fill`, `style_blend_if`, `style_bevel_smooth`,
  `style_bevel_chisel`, `style_inside_layer`. With them, `style_model`'s choices, which cross as their places.
  Still Rust in them: the styles' types, JSON and defaults; the planes and box pairs' memory, whose allocation may fail; a
  sampler's fill, stops and field; and the walk of the shadow inside the layer, whose stack and ink are a document's.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  For later batches: a contour crosses as `ContourRecord`, a gradient as `Numbers` and `Stop`s (`style_gradient.Sampler`).
  Tested: `core/tests/blood_style_{planes,gradient,bevel}.rs` in `suite_blood_2` (the law's matte, a curve's values and a
  table's reading in binary64, every preset, Range and grain), `make gate`, and on the Release app the stacked
  effects, style presets, Pattern Overlay, adjustment style, pass-through style, multichannel Blend If, gradient library,
  Gradient Map, linear-light, regional style (13A-2b, 3b, 3b-ii, 3c, 4b-ii-b-2), regional plan, Define Pattern, layer comps,
  12E-2b, path shape layer, Behind and Clear, document duplicate, mode loss, CMYK mode, structure, edit, plates, artwork and
  adjust, Indexed, Bitmap, Grayscale and Lab drives (Lab without its fixture checks). Stroke fill, 10D Blend If, gradient
  fill PSD, PSD exchange, Duotone and 11F (F36; its gates after that one pass) each fail at a check the all-Rust app fails
  too, and the 10B external drive stops at its own fixtures' hashes, so the parity tests and the Rust suite cover those.
  Time against Rust, best of 6 on 1.5 megapixels: the bevel's shading 0.95, a band, the matte and Soften 1.1 to 1.2, a
  bevel's height, the Shape Burst, the cut and the facet 1.3 to 1.4, a glow's ramp 2.2, a contour's map 2.5 (0.7 ms),
  noise 3.3 (1.8 ms), a mapped blur 3.2. One crossing a pixel until Phase 5: Blend If's weight 19 ns against 5, a gradient's
  place 18 against 6 and its colour 26 against 4.
- 3n, style effects: the ten `style_fx_*`, `cmyk_style_row`, `cmyk_artwork_render`, `cmyk_adjust`, `cmyk_adjust_ink`. With
  them, what they call: the alpha a contribution lands with (`style_composite`), the drawn curves' 15-bit reading
  (`adjust_curves`), and the typed renderer's `checked_alpha` and `typed_coverage_byte`.
  Still Rust in them: the contributions and their settings' skips; the law's memory, lent between two calls, and so the
  order of a bevel law's stages; the order of a CMYK record's steps, between which its members and its adjustment are a
  document's; the ops' JSON; and an artwork's list, samplers and two conversions to ink.
  None of them ran on more than one thread. No difference from Rust is excused in these.
  3m's fix: a matte or a band of a coverage that is not `w × h` is refused again, not a trap.
  For later batches: `style_matte.Soft` is what a soft effect crosses as, `CmykAdjustment::apply_run` takes a run of inks,
  `Stop::colored` colours a fill's stops, and an artwork's pass takes a batch of 4,096 pixels.
  Tested: `core/tests/blood_style_effects.rs` (every effect at its limits under every mode, from 8-bit, 16-bit and float
  shapes), `blood_cmyk_rows.rs` (each on ink at 8 and 16 bits, and every path a record takes) and `blood_cmyk_ops.rs` in
  `suite_blood_2`, `make gate`, and on the Release app 3m's drives with the pattern fill layer, 12E-2, CMYK export and solid
  fill PSD ones, with the same results: those that fail do so word for word as they did after 3m.
  Time against Rust, best of 6 on 1.5 megapixels: a shadow, a glow and Satin 1.1 to 1.25, a stroke 1.4, a bevel 1.3 to 1.7,
  an overlay 1.3 to 1.6, a styled ink row 0.65. One crossing a pixel until Phase 5: where a contribution lands 14.5 ns
  against 1.5, a typed alpha's check 12 against 0.6, an ink adjusted alone 40 against 15 in a run.
- The loops that call these for each pixel are mostly in document modules (`doc.rs`,
  `precision_render.rs`, `style_composite.rs`), so they keep the cost of the crossing until Phase 5.
- Next: the colour modes and the rest.

## Open, upstream

- A trap keeps the memory the call owned: [anomalyco/blood#950](https://github.com/anomalyco/blood/issues/950).
  Phase 5 needs an answer, since Blood would then own document pixels.
- Blood 0.0.26 refuses `.len()` on a `view` slice field of a struct; `.len` works (`poisson.blood`).
- A release build's `max` or `min` against a constant answers NaN for a signaling NaN; the port calls
  `blood/float.blood`, and `blood_boundary.rs` has the canary.
- Two compiler faults with workarounds:
  [#535](https://github.com/anomalyco/blood/issues/535) and
  [#1770](https://github.com/anomalyco/blood/issues/1770).
