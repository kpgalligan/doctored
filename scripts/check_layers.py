#!/usr/bin/env python3
"""Check core/CLAUDE.md's "Layers" rule for the kernel modules, where `blood/` may reach memory by its address, and that the codecs are
behind their crate. A step of `make lint`.

Standard library only. It reads source text, nothing else:

    python3 scripts/check_layers.py

A kernel module (`KERNEL_MODULES`, file names under `core/src`) holds a
feature's pixel math as free functions, so it must not name the document or
hub types (`FORBIDDEN`, matched as whole words). Comments, string literals
and char literals are blanked before the scan; lifetimes and loop labels stay
code. It fails on each line of a kernel module that names one of them and on
a listed module that does not exist. One line per failure on stdout, then a
summary line. Exit 0 when every check holds, 1 otherwise.

A new kernel module is added to `KERNEL_MODULES`.

`blood/block.blood` is the one file of the Blood package that turns a number into memory (blood/CLAUDE.md, "Blocks"), so
the check also fails on any other file under `blood/` that names `std.Unsafe`, `std.ffi`, an `@indirect` call, one of the
system's memory calls or a host call of the block module (`BY_ADDRESS`), outside a comment.

Every third-party codec is behind the crate `codecs/` (`designs/blood-port-codecs.md`): `core/Cargo.toml`'s `[dependencies]` are
`CORE_DEPENDENCIES` and no more, and its `[dev-dependencies]` ask of a library that crate has too for the same features, since
cargo builds one library for both and the tests would else run another than the app. Only `core/src/codecs*.rs` call it.

Every file under `core/src` is a module of the crate: one that no `mod` names is never compiled, and nothing else would say so.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

KERNEL_MODULES: tuple[str, ...] = (
    "adjust_color.rs",
    "align_distortion.rs",
    "align_distortion_match.rs",
    "align_projection.rs",
    "align_vignette.rs",
    "adjust_color_balance.rs",
    "adjust_hue_saturation.rs",
    "adjust_levels.rs",
    "adjust_mix.rs",
    "adjust_replace_color.rs",
    "adjust_tone.rs",
    "adjust_white_balance.rs",
    "art_history_stroke.rs",
    "artwork_ops_coverage.rs",
    "artwork_window.rs",
    "background_eraser.rs",
    "bayesian_color.rs",
    "bayesian_matting.rs",
    "bitmap_codec.rs",
    "bitmap_method.rs",
    "blend.rs",
    "blend_fill.rs",
    "blend_float.rs",
    "brush_colour.rs",
    "brush_dual.rs",
    "brush_dynamics.rs",
    "brush_overlay.rs",
    "brush_texture.rs",
    "clip_unit.rs",
    "closed_form_matting.rs",
    "cmyk_adjust.rs",
    "cmyk_adjust_ink.rs",
    "cmyk_artwork_render.rs",
    "cmyk_composite.rs",
    "cmyk_style_row.rs",
    "color_range_band.rs",
    "crop_background.rs",
    "depth_blur.rs",
    "display_encoding.rs",
    "duotone_ado.rs",
    "duotone_ink.rs",
    "edge_map.rs",
    "edge_refine.rs",
    "edge_trace.rs",
    "equalize.rs",
    "exr_float.rs",
    "fade.rs",
    "feature_register.rs",
    "file_info.rs",
    "fill_align_box.rs",
    "flat_png.rs",
    "filter_kernels.rs",
    "float_primaries.rs",
    "focus_area.rs",
    "focus_stack.rs",
    "foreground_protection.rs",
    "foreground_solve.rs",
    "gaussian_blur_filter.rs",
    "gaussian_plane.rs",
    "gen_fill.rs",
    "gen_variations.rs",
    "gradient_field.rs",
    "graph_cut.rs",
    "gray_encode.rs",
    "gray_working.rs",
    "hdr_local_adaptation.rs",
    "hdr_toning.rs",
    "hdr_transfer.rs",
    "heal_components.rs",
    "indexed_act.rs",
    "indexed_dither.rs",
    "indexed_edge.rs",
    "indexed_palette.rs",
    "indexed_psd_records.rs",
    "inpaint_em.rs",
    "inpaint_sample.rs",
    "jxl_encode.rs",
    "lab_blend.rs",
    "lab_encode.rs",
    "lab_select.rs",
    "lab_stack.rs",
    "lab_tone.rs",
    "landmark_region.rs",
    "layer_detail.rs",
    "lens_db.rs",
    "lens_interp.rs",
    "lens_model.rs",
    "liquify.rs",
    "local_detail.rs",
    "mask_grow.rs",
    "merge_hdr.rs",
    "model_mask.rs",
    "neural_colorize.rs",
    "neural_tiling.rs",
    "oklab.rs",
    "opacity_byte.rs",
    "ops.rs",
    "ops_filters.rs",
    "ops_photographic.rs",
    "ops_spatial.rs",
    "outline_envelope.rs",
    "outline_map.rs",
    "panorama_gain.rs",
    "panorama_seam.rs",
    "paint_mode.rs",
    "patchmatch.rs",
    "path_along.rs",
    "path_edit.rs",
    "path_flatten.rs",
    "path_geometry.rs",
    "pixels.rs",
    "path_trace.rs",
    "pattern_define.rs",
    "pattern_presets.rs",
    "pattern_samples.rs",
    "pattern_tile.rs",
    "perspective_crop.rs",
    "perspective_mesh.rs",
    "perspective_plane.rs",
    "perspective_warp.rs",
    "plane_blur.rs",
    "plane_scale_offset.rs",
    "plane_swatch.rs",
    "png_declared.rs",
    "png_rows8.rs",
    "png_rows8_read.rs",
    "poisson.rs",
    "psd_comp_records.rs",
    "psd_framing.rs",
    "psd_layer_records.rs",
    "psd_path_records.rs",
    "psd_spot_records.rs",
    "puppet_arap.rs",
    "puppet_mesh.rs",
    "puppet_render.rs",
    "radiance_hdr.rs",
    "raw_local_range.rs",
    "raw_local_tone.rs",
    "reference_point.rs",
    "remove_model.rs",
    "render_clouds.rs",
    "retouch_brush.rs",
    "retouch_coverage.rs",
    "retouch_encoding.rs",
    "retouch_smudge.rs",
    "sampled_matting.rs",
    "sampling.rs",
    "sampling_box.rs",
    "sampling_denoise.rs",
    "sampling_develop_filter.rs",
    "sampling_disc.rs",
    "sampling_gaussian.rs",
    "sampling_gaussian_fast.rs",
    "sampling_lens.rs",
    "sampling_linear.rs",
    "sampling_motion.rs",
    "sampling_offset.rs",
    "sampling_presence.rs",
    "sampling_radial.rs",
    "sampling_rank.rs",
    "sampling_smart_sharpen.rs",
    "sampling_surface.rs",
    "sampling_walk.rs",
    "selection_paint.rs",
    "selection_quick.rs",
    "sha256.rs",
    "sky_decontaminate.rs",
    "sky_group.rs",
    "sky_harmonize.rs",
    "spot_heal_type.rs",
    "spot_overprint.rs",
    "stack_stat.rs",
    "style_bevel_chisel.rs",
    "style_bevel_smooth.rs",
    "style_blend_if.rs",
    "style_contour.rs",
    "style_fx_bevel_emboss.rs",
    "style_fx_color_overlay.rs",
    "style_fx_drop_shadow.rs",
    "style_fx_gradient_overlay.rs",
    "style_fx_inner_glow.rs",
    "style_fx_inner_shadow.rs",
    "style_fx_outer_glow.rs",
    "style_fx_pattern_overlay.rs",
    "style_fx_satin.rs",
    "style_fx_stroke.rs",
    "style_glow_gradient.rs",
    "style_gradient.rs",
    "style_inside_layer.rs",
    "style_matte.rs",
    "style_plane_ops.rs",
    "style_stroke_distance.rs",
    "style_stroke_fill.rs",
    "thumbnail_reduce.rs",
    "tiff_directory.rs",
    "tiff_layer_block.rs",
    "tiff_layers.rs",
    "tiff_pages.rs",
    "tiff_spot_samples.rs",
    "tile_pool.rs",
    "tile_pool_codec.rs",
    "tiled_soft_matting.rs",
    "trim_bounds.rs",
    "trimap_strokes.rs",
    "unpremultiply.rs",
    "vector_mask_combine.rs",
)
FORBIDDEN: tuple[str, ...] = ("DrDocument", "Layer", "PrecisionDocument", "PrecisionDocumentLayer",
                              "PrecisionImage", "Adjustment", "LayerStyle", "IccProfile", "Inventory")
FORBIDDEN_WORDS = re.compile(r"\b(?:" + "|".join(FORBIDDEN) + r")\b")
# `r"…"`, `r#"…"#`, `br…`, `cr…`: the prefix and its hashes, up to the opening quote.
RAW_STRING = re.compile(r'(?:br|cr|r)(#*)"')
# A quote, one character or one escape on the same line, then a quote. Every
# other `'` (a lifetime, a loop label) is code.
CHAR_LITERAL = re.compile(r"'(?:\\(?:x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f_]{1,8}\}|[^\n])|[^\\\n'])'")


def code_lines(text: str) -> list[tuple[int, str]]:
    """(1-based line, line) for every line of `text`, with comments and literals blanked.

    Blanked: `//` comments (doc comments included), nested `/* */` comments,
    string literals (escapes, raw strings) and char literals. Blanking keeps
    every newline, so line numbers hold.
    """
    out = list(text)
    length = len(text)

    def blank(start: int, end: int) -> None:
        for index in range(start, end):
            if out[index] != "\n":
                out[index] = " "

    i = 0
    while i < length:
        char = text[i]
        if text.startswith("//", i):
            end = text.find("\n", i)
            end = length if end < 0 else end
            blank(i, end)
            i = end
            continue
        if text.startswith("/*", i):
            depth, end = 0, i
            while end < length:
                if text.startswith("/*", end):
                    depth, end = depth + 1, end + 2
                elif text.startswith("*/", end):
                    depth, end = depth - 1, end + 2
                    if depth == 0:
                        break
                else:
                    end += 1
            blank(i, end)
            i = end
            continue
        after_word = i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_")
        raw = None if after_word else RAW_STRING.match(text, i)
        if raw:
            close = text.find('"' + raw.group(1), raw.end())
            end = length if close < 0 else close + 1 + len(raw.group(1))
            blank(i, end)
            i = end
            continue
        if char == '"':
            end = i + 1
            while end < length and text[end] != '"':
                end += 2 if text[end] == "\\" else 1
            end = min(end + 1, length)
            blank(i, end)
            i = end
            continue
        if char == "'":
            literal = CHAR_LITERAL.match(text, i)
            if literal:
                blank(i, literal.end())
                i = literal.end()
                continue
        i += 1
    return list(enumerate("".join(out).split("\n"), start=1))


def check(root: Path) -> list[str]:
    errors = []
    for name in KERNEL_MODULES:
        path = root / "core/src" / name
        if not path.is_file():
            errors.append(f"error: core/src/{name}: in KERNEL_MODULES but missing")
            continue
        for number, line in code_lines(path.read_text(encoding="utf-8")):
            named = dict.fromkeys(FORBIDDEN_WORDS.findall(line))
            for word in named:
                errors.append(f"error: core/src/{name}:{number}: names {word}; a kernel module must not name the "
                              'document or hub types (core/CLAUDE.md "Layers")')
    return errors


BLOCK_MODULE = "block.blood"
BY_ADDRESS = re.compile(r'std\.Unsafe\b|std\.ffi\b|@indirect\b|"(?:mem(?:cpy|move|cmp|set)|drb_block_(?:make|retain|release|discard|blank))"')


def without_comment(line: str) -> str:
    """A Blood line up to its `//`, one inside a string not being a comment."""
    at = line.find("//")
    while at >= 0 and line.count('"', 0, at) % 2:
        at = line.find("//", at + 2)
    return line if at < 0 else line[:at]


def check_blood(root: Path) -> list[str]:
    errors = []
    if not (root / "blood" / BLOCK_MODULE).is_file():
        errors.append(f"error: blood/{BLOCK_MODULE}: missing")
    for path in sorted((root / "blood").rglob("*.blood")):
        if path.name in (BLOCK_MODULE, "package.blood"):
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").split("\n"), start=1):
            for word in dict.fromkeys(BY_ADDRESS.findall(without_comment(line))):
                errors.append(f"error: {path.relative_to(root)}:{number}: names {word}; only blood/{BLOCK_MODULE} reaches "
                              'memory by its address (blood/CLAUDE.md "Blocks")')
    return errors


CORE_DEPENDENCIES = {"doctored-codecs", "serde", "serde_json", "tiny_http", "libc"}
CODEC_CALL = re.compile(r"\bdrc_\w+")


def form(wanted: str | dict) -> tuple[bool, list[str]]:
    """Whether a dependency takes its library's default features, and which others."""
    if isinstance(wanted, str):
        return True, []
    return wanted.get("default-features", True), sorted(wanted.get("features", []))


def check_codecs(root: Path) -> list[str]:
    core = tomllib.loads((root / "core/Cargo.toml").read_text(encoding="utf-8"))
    codecs = tomllib.loads((root / "codecs/Cargo.toml").read_text(encoding="utf-8"))["dependencies"]
    errors = [f"error: core/Cargo.toml: [dependencies] names {name}; a third-party codec goes in codecs/Cargo.toml "
              "(designs/blood-port-codecs.md)" for name in core["dependencies"] if name not in CORE_DEPENDENCIES]
    for name, wanted in core["dev-dependencies"].items():
        if name in codecs and form(wanted) != form(codecs[name]):
            errors.append(f"error: core/Cargo.toml: [dev-dependencies] asks for other features of {name} than codecs/Cargo.toml")
    for path in sorted((root / "core/src").rglob("*.rs")):
        # `blood_probe_png.rs` is the tests' way to the calls themselves.
        if path.name.startswith("codecs") or path.name == "blood_probe_png.rs":
            continue
        for number, line in code_lines(path.read_text(encoding="utf-8")):
            for call in dict.fromkeys(CODEC_CALL.findall(line)):
                errors.append(f"error: {path.relative_to(root)}:{number}: calls {call}; only core/src/codecs*.rs do")
    return errors


MODULE = re.compile(r'(?:#\[path\s*=\s*"([^"]+)"\]\s*(?:#\[[^\]]*\]\s*)*)?(?:pub(?:\([^)]*\))?\s+)?\bmod\s+(\w+)\s*;')


def check_modules(root: Path) -> list[str]:
    source = root / "core/src"
    named, waiting = set(), [source / "lib.rs"]
    while waiting:
        path = waiting.pop()
        if path in named or not path.is_file():
            continue
        named.add(path)
        folder = path.parent if path.name in ("lib.rs", "mod.rs") else path.parent / path.stem
        text = path.read_text(encoding="utf-8")
        # Without its comments; a `#[path]`'s own string stays.
        code = "\n".join(line if "path" in line and not line.lstrip().startswith("//") else blanked
                         for line, (_, blanked) in zip(text.split("\n"), code_lines(text)))
        for at, name in MODULE.findall(code):
            waiting += [path.parent / at] if at else [folder / f"{name}.rs", folder / name / "mod.rs"]
    return [f"error: {path.relative_to(root)}: no `mod` names it, so it is not compiled"
            for path in sorted(source.rglob("*.rs")) if path not in named]


def main() -> int:
    errors = check(ROOT) + check_blood(ROOT) + check_codecs(ROOT) + check_modules(ROOT)
    for message in errors:
        print(message)
    if errors:
        print(f"check_layers: {len(errors)} failures")
        return 1
    print(f"check_layers: ok ({len(KERNEL_MODULES)} kernel modules; memory by address in blood/{BLOCK_MODULE} alone; "
          "the codecs behind codecs/; every file of core/src a module)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
