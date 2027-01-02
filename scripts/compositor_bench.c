// The time of whole flattens of a byte document, or of the views a canvas draws of it, one line a case: `name<TAB>megapixels<TAB>milliseconds`, the least of
// several runs.
// scripts/compositor_bench.py compiles it against each core library it compares and runs them in turn.
//
//     compositor_bench <canvas width> <canvas height> <rounds> [part of a case's name, or "" for all] [views]

#include <math.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "doctored_core.h"

typedef struct { DrDocument *doc; uint32_t w, h; } Stack;

static uint64_t noise = 88172645463325252ull;
static uint64_t next(void) { noise ^= noise << 13; noise ^= noise >> 7; return noise ^= noise << 17; }

// A ramp under three bits of noise, its alpha noise too or whole.
static DrImage *picture(uint32_t w, uint32_t h, bool alpha) {
    uint8_t *px = malloc((size_t)w * h * 4);
    for (size_t i = 0; i < (size_t)w * h; i++) {
        uint64_t v = next();
        px[i * 4] = (uint8_t)(i % w / 4) ^ (v & 7);
        px[i * 4 + 1] = (uint8_t)(i / w / 4);
        px[i * 4 + 2] = (uint8_t)v;
        px[i * 4 + 3] = alpha ? (uint8_t)(v >> 24) : 255;
    }
    DrImage *image = dr_image_from_rgba(px, w, h);
    free(px);
    return image;
}

// Where a stack the core refuses is left out: twenty layers of 24 megapixels are more than a document may hold.
static jmp_buf refused;

static void set(Stack *s, DrDocument *made, const char *what) {
    if (!made) { fprintf(stderr, "refused: %s of %u x %u\n", what, s->w, s->h); longjmp(refused, 1); }
    dr_doc_free(s->doc);
    s->doc = made;
}
static size_t top(const Stack *s) { return dr_doc_layer_count(s->doc) - 1; }

static void layer(Stack *s, uint32_t w, uint32_t h, int mode, float opacity) {
    DrImage *image = picture(w, h, true);
    set(s, dr_doc_add_image_layer_at(s->doc, top(s), image, "layer", 0, 0), "a layer");
    dr_image_free(image);
    if (mode) set(s, dr_doc_with_layer_blend_mode(s->doc, top(s), (DrBlendMode)mode), "a mode");
    if (opacity < 1) set(s, dr_doc_with_layer_opacity(s->doc, top(s), opacity), "an opacity");
}
static void layers(Stack *s, int count, int mode) { while (count--) layer(s, s->w, s->h, mode, 0.8f); }

static void mask(Stack *s, size_t at) {
    size_t n = (size_t)s->w * s->h;
    uint8_t *c = malloc(n);
    for (size_t i = 0; i < n; i++) c[i] = (uint8_t)(i / 7);
    set(s, dr_doc_set_mask(s->doc, at, c, s->w, s->h, 0, 0, true, 0), "a mask");
    free(c);
}

static void group(Stack *s, size_t a, size_t b, int mode) {
    size_t idx[8], n = 0, at, x[64], y[64], xs, ys;
    for (size_t i = a; i <= b; i++) idx[n++] = i;
    set(s, dr_doc_group_layers(s->doc, idx, n, "group", &at, x, &xs, y, &ys, 64), "a group");
    DrDocument *made = dr_doc_with_layer_blend_mode(s->doc, at, (DrBlendMode)mode);
    if (made) set(s, made, "a group's mode");
}

static void adjust(Stack *s, const char *op, const char *params) {
    layer(s, 8, 8, 0, 1);
    size_t room = strlen(params) + 128;
    char *meta = malloc(room);
    snprintf(meta, room, "{\"type\":\"adjust\",\"op\":\"%s\",\"params\":{%s}}", op, params);
    set(s, dr_doc_with_layer_meta(s->doc, top(s), meta), op);
    free(meta);
}

static void style(Stack *s, const char *json) {
    char *err = NULL;
    set(s, dr_doc_set_layer_style(s->doc, top(s), json, &err), json);
}

// A 17-point cube of a gentle curve, in the base64 its description holds.
static void lookup(Stack *s) {
    enum { N = 17, BYTES = N * N * N * 12 };
    static const char T[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    float *table = malloc(BYTES);
    for (int i = 0; i < N * N * N; i++) {
        int at[3] = { i % N, i / N % N, i / N / N };
        for (int c = 0; c < 3; c++) table[i * 3 + c] = powf(at[c] / 16.0f, 0.8f);
    }
    const uint8_t *raw = (const uint8_t *)table;
    char *params = malloc(BYTES / 3 * 4 + 64);
    char *out = params + sprintf(params, "\"kind\":\"3d\",\"size\":17,\"table\":\"");
    for (int i = 0; i < BYTES; i += 3) {
        uint32_t v = (uint32_t)raw[i] << 16 | (uint32_t)raw[i + 1] << 8 | raw[i + 2];
        for (int k = 18; k >= 0; k -= 6) *out++ = T[v >> k & 63];
    }
    strcpy(out, "\"");
    adjust(s, "color_lookup", params);
    free(params);
    free(table);
}

typedef struct { const char *name, *op, *params; } Adjustment;
#define RAMP "\"gradient\":{\"stops\":[{\"position\":0,\"color\":\"#102040\",\"opacity\":1},{\"position\":1,\"color\":\"#ffe0a0\",\"opacity\":1}]}"
static const Adjustment ADJUSTMENTS[] = {
    { "brightness contrast", "bcs", "\"legacy\":false,\"brightness\":0.3,\"contrast\":0.2,\"saturation\":0.1" },
    { "brightness contrast, legacy", "bcs", "\"brightness\":0.3,\"contrast\":0.2,\"saturation\":0.1" },
    { "levels", "levels", "\"black\":0.1,\"white\":0.9,\"gamma\":1.3" },
    { "curves", "curves", "\"rgb\":[[0,0],[100,150],[255,255]]" },
    { "invert", "invert", "" },
    { "threshold", "threshold", "\"level\":0.4" },
    { "posterize", "posterize", "\"levels\":5" },
    { "exposure, legacy", "exposure", "\"exposure\":0.7,\"gamma\":1.2" },
    { "exposure", "exposure", "\"evaluation\":\"document_v2\",\"exposure\":0.7" },
    { "vibrance", "vibrance", "\"vibrance\":0.5,\"saturation\":0.2" },
    { "hue saturation", "hue_saturation", "\"hue\":30,\"saturation\":0.3,\"bands\":{\"reds\":{\"saturation\":0.4}}" },
    { "color balance", "color_balance", "\"midtones\":{\"cyan_red\":0.4}" },
    { "black and white", "black_and_white", "\"tint\":true" },
    { "photo filter", "photo_filter", "\"density\":0.4" },
    { "channel mixer", "channel_mixer", "\"red\":{\"r\":0.7,\"g\":0.3}" },
    { "selective color", "selective_color", "\"reds\":{\"c\":0.4},\"neutrals\":{\"m\":-0.3}" },
    { "shadows highlights", "shadows_highlights", "\"shadows\":{\"amount\":0.5}" },
    { "white balance, legacy", "white_balance", "\"temperature\":5000" },
    { "white balance", "white_balance", "\"evaluation\":\"document_v2\",\"temperature\":5000" },
    { "gradient map", "gradient_map", RAMP },
    { "gradient map, classic", "gradient_map", "\"method\":\"classic\"," RAMP },
    { "replace color", "replace_color", "\"colors\":[\"#4060a0\"],\"hue\":40" },
};

typedef struct { const char *name, *json; } Styled;
#define EFFECTS(list) "{\"version\":1,\"effects\":[" list "]}"
#define BLEND_IF "\"blend_if\":{\"channel\":\"gray\",\"this_layer\":[0,20,200,255],\"underlying\":[10,40,255,255]}"
static const Styled STYLES[] = {
    { "fill", "{\"version\":1,\"fill_opacity\":0.5,\"effects\":[]}" },
    { "blend if", "{\"version\":1," BLEND_IF ",\"effects\":[]}" },
    { "color overlay", EFFECTS("{\"type\":\"color_overlay\",\"color\":\"#3366cc\",\"opacity\":0.5}") },
    { "gradient overlay", EFFECTS("{\"type\":\"gradient_overlay\",\"opacity\":0.7}") },
    { "drop shadow, inside stroke", EFFECTS("{\"type\":\"drop_shadow\"},{\"type\":\"stroke\",\"size\":3,\"position\":\"inside\"}") },
    { "inner shadow", EFFECTS("{\"type\":\"inner_shadow\"}") },
    { "knockout", "{\"version\":1,\"fill_opacity\":0.4,\"knockout\":\"shallow\",\"effects\":[]}" },
};

enum { PLAIN = 13, ADJUSTED = sizeof ADJUSTMENTS / sizeof *ADJUSTMENTS, STYLED = sizeof STYLES / sizeof *STYLES };

// Builds case `k` on a stack of one opaque layer and says its name.
static void build(Stack *s, int k, char *name, size_t room) {
    static const char *NAMES[PLAIN] = { "1 layer", "5 normal", "20 normal", "5 multiply", "3 soft light", "3 linear light", "3 luminosity", "3 dissolve",
        "2 masked", "clip run of 2", "group in a group", "gated pass through", "linear-light evaluation" };
    if (k >= PLAIN + ADJUSTED + STYLED + 1) {
        snprintf(name, room, "adjustment: color lookup");
        lookup(s);
        return;
    }
    if (k == PLAIN + ADJUSTED + STYLED) {
        snprintf(name, room, "style: an adjustment's");
        adjust(s, "curves", "\"rgb\":[[0,0],[100,150],[255,255]]");
        style(s, "{\"version\":1,\"fill_opacity\":0.5," BLEND_IF ",\"effects\":[]}");
        return;
    }
    if (k >= PLAIN + ADJUSTED) {
        const Styled *it = &STYLES[k - PLAIN - ADJUSTED];
        snprintf(name, room, "style: %s", it->name);
        layer(s, s->w, s->h, 0, 1);
        style(s, it->json);
        return;
    }
    if (k >= PLAIN) {
        const Adjustment *it = &ADJUSTMENTS[k - PLAIN];
        snprintf(name, room, "adjustment: %s", it->name);
        adjust(s, it->op, it->params);
        return;
    }
    snprintf(name, room, "%s", NAMES[k]);
    switch (k) {
    case 0: break;
    case 1: layers(s, 4, 0); break;
    case 2: layers(s, 19, 0); break;
    case 3: layers(s, 4, DR_BLEND_MULTIPLY); break;
    case 4: layers(s, 2, DR_BLEND_SOFT_LIGHT); break;
    case 5: layers(s, 2, DR_BLEND_LINEAR_LIGHT); break;
    case 6: layers(s, 2, DR_BLEND_LUMINOSITY); break;
    case 7: layers(s, 2, DR_BLEND_DISSOLVE); break;
    case 8: layers(s, 2, 0); mask(s, 1); mask(s, 2); break;
    case 9:
        layers(s, 3, 0);
        set(s, dr_doc_with_layer_clipped(s->doc, 2, true), "a clip");
        set(s, dr_doc_with_layer_clipped(s->doc, 3, true), "a clip");
        break;
    case 10: layers(s, 4, 0); group(s, 1, 2, 0); group(s, 3, 4, 0); break;
    case 11:
        layers(s, 3, 0);
        group(s, 1, 2, DR_BLEND_PASS_THROUGH);
        set(s, dr_doc_with_layer_opacity(s->doc, 3, 0.5f), "a group's opacity");
        break;
    default: {
        char *err = NULL;
        layers(s, 2, 0);
        set(s, dr_doc_set_evaluation(s->doc, 1, &err), "the evaluation");
    }
    }
}

static double milliseconds(void) { return (double)clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1e6; }

static void flatten(const Stack *s) {
    char *err = NULL;
    DrImage *image = dr_doc_flattened(s->doc, 0, NULL, &err);
    if (!image) { fprintf(stderr, "flatten: %s\n", err ? err : "nothing"); exit(1); }
    dr_image_free(image);
}

// What a canvas asks for: a window of 2000 x 1300 of its pixels at four zooms, and a small rectangle that changed.
typedef struct { const char *name; uint32_t w, h, step; int runs; } View;
static const View VIEWS[] = {
    { "1:1", 2000, 1300, 1, 1 }, { "1:2", 4000, 2600, 2, 1 }, { "1:4", 8000, 5200, 4, 1 }, { "1:8", 16000, 10400, 8, 1 }, { "a dirty rectangle", 96, 64, 1, 40 },
};
enum { ZOOMS = sizeof VIEWS / sizeof *VIEWS };

static uint32_t least(uint32_t a, uint32_t b) { return a < b ? a : b; }

// False where a region does not admit the stack.
static bool view(const Stack *s, const View *v) {
    char *err = NULL;
    uint32_t w = least(v->w, s->w), h = least(v->h, s->h);
    uint32_t x = least(513, s->w - w), y = least(301, s->h - h);
    for (int i = 0; i < v->runs; i++) {
        DrImage *image = dr_doc_render_region(s->doc, x, y, w, h, v->step, UINT64_MAX, NULL, &err);
        if (!image) { dr_string_free(err); return false; }
        dr_image_free(image);
    }
    return true;
}

static void time_views(const Stack *s, const char *name, int rounds) {
    for (int k = 0; k < ZOOMS; k++) {
        const View *v = &VIEWS[k];
        if (!view(s, v)) return;
        double best = HUGE_VAL;
        for (int i = 0; i < rounds; i++) {
            double from = milliseconds();
            view(s, v);
            best = fmin(best, (milliseconds() - from) / v->runs);
        }
        printf("%s, %s\t%.1f\t%.4f\n", name, v->name, (double)s->w * s->h / 1e6, best);
        fflush(stdout);
    }
}

int main(int argc, char **argv) {
    if (argc < 4) { fprintf(stderr, "compositor_bench <width> <height> <rounds> [part of a name] [views]\n"); return 2; }
    uint32_t w = (uint32_t)atoi(argv[1]), h = (uint32_t)atoi(argv[2]);
    int rounds = atoi(argv[3]);
    bool views = argc > 5 && !strcmp(argv[5], "views");
    for (volatile int k = 0; k < PLAIN + ADJUSTED + STYLED + 2; k++) {
        // The name alone first, on a canvas of a pixel, so that a case left out costs nothing.
        char name[128];
        for (volatile int whole = 0; whole < 2; whole++) {
            static Stack s;
            s = (Stack) { NULL, whole ? w : 1, whole ? h : 1 };
            DrImage *base = picture(s.w, s.h, false);
            s.doc = dr_doc_from_image(base);
            dr_image_free(base);
            if (setjmp(refused)) { dr_doc_free(s.doc); break; }
            build(&s, k, name, sizeof name);
            bool wanted = argc < 5 || strstr(name, argv[4]);
            if (whole && views) {
                time_views(&s, name, rounds);
            } else if (whole) {
                // Once unmeasured: a style's planes and a mask's are kept from then on.
                flatten(&s);
                double best = HUGE_VAL;
                for (int i = 0; i < rounds; i++) {
                    double from = milliseconds();
                    flatten(&s);
                    best = fmin(best, milliseconds() - from);
                }
                printf("%s\t%.1f\t%.3f\n", name, (double)w * h / 1e6, best);
                fflush(stdout);
            }
            dr_doc_free(s.doc);
            if (!wanted) break;
        }
    }
    return 0;
}
