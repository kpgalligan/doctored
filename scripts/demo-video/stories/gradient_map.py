"""A Gradient Map adjustment layer: a snowy peak turned into a purple and orange duotone, then
softened with the layer's opacity. A short quick tip (issue #90).

The explainer draws the idea (graphics/dr-gradmap.js: a tone strip over the map's gradient, and a
midtone, a shadow and a highlight each dropped from its brightness to the same place on the
gradient, where it takes that colour); the app beats then do it in Doctored through the demo
driver.

The two colours come first, from the tool rail: `{"rail": "foreground"}` and `{"rail":
"background"}` open Doctored's own Color Picker sheet (ColorPickerSheetController, 560 x 509 pt,
its hex field `picker-hex`, then OK), as the Text video does. Layer > New Adjustment Layer >
Gradient Map... (EditorViewController.newAdjustmentLayerOp, AppDelegate+LayerMenu) then opens
GradientMapSheet in its create mode over the window. It previews the whole stack on the captured
handles as each control changes (AdjustmentSheet.requestPreview, debounced by PreviewRenderer)
and adds the layer on Apply, named Gradient Map, with a reveal-all mask, as one undo step. The
sheet, top to bottom: the saved-preset row (AdjustmentPresetControl, "Preset:" reading Default),
the ramp (GradientEditorView, 376 x 72 pt: stops in the bar under it, midpoint diamonds), the
"Gradient:" pop-up for the ramp itself (Custom, Black → White, White → Black, Foreground →
Background, then the user's saved gradients), Method (Classic), Smoothness, Reverse, Dither, the
Selected stop fields (Position, Opacity, the Color well), the Selected diamond's Midpoint, the
footnote "document-space colors · 1 undo", Cancel and Apply. It opens on Black → White, so the
first preview is the photo's Rec. 709 luma in grey. Foreground → Background
(GradientMapSheet.presetStops) builds a two-stop ramp from the rail's foreground and background
colours, converted once from sRGB to the document's numbers. A stop's own colour is set through
the Color well, which opens the Color Picker over the dialog; when the takes were made it opened
the macOS Colors panel the driver cannot reach, which is why the story sets the rail's colours
instead. The sheet was 420 x 558 pt then (the docs capture, 840 x 1116 px), inside the recorded
content.

The ramp's Gradient pop-up is `gradient-map-preset` (for `choose`) and the ramp view
`gradient-map-ramp` (for a move with `at`), both named for the driver in DV-21.

The photo is snowy-peak.jpg (Drew Patrick Miller on Unsplash, picsum 676), downscaled from
5000 x 3324 to 2500 x 1662: at the full size each tick of the Layers panel's Opacity slider
re-rendered the Gradient Map for about 0.47 s on the main thread, and take 1's 1.2 s slide froze
the window for 34 s (0.9 s an MCP opacity change, against 0.23 s at 2500 px). It shows a snowy
peak at about x 0.71, y 0.17 under a pale blue-grey cloudy sky, a long snow slope running down
to the left (x 0.05-0.4, y 0.45-0.65 at the left) and dark pine forest across the bottom (x 0-1,
y 0.75-1). Checked over MCP in a background instance of a renamed copy of the Release app,
2026-12-06 (add_adjustment_layer, edit_adjustment_layer with the stops Foreground → Background
writes, set_layer_properties, render): the default map is a clean grey version; #2E1A47 →
#F4A259 makes the forest a deep purple, the snow a pale orange and the sky a warm peach, the
boldest of five pairs tried (navy/peach, teal/cream, Prussian blue/white and indigo/gold read
softer); at 70 % opacity some of the snow's white and the sky's blue come back. The add took
0.61 s, each edit 0.68-0.74 s, each opacity change about 0.8 s and each render 0.13-0.26 s, so a
sheet preview lands about a second after its change and every result is held 2 s.

Layout: the take records 1600 x 900 pt of content (`content`), as Black & White does. macOS 26
centres the sheet in the window's frame, so by estimate (rail and panel widths, not measured in
a take) it covers about x 0.43-0.78 and y 0.12-0.82 of the fitted photo; the snow slope and the
forest at the photo's left, where the pointer rests during the sheet beats, stay in sight, and
the sheet ends above the caption bar (at 1280 x 720 its foot would reach about 958 of the
frame's 1080 lines, into the captions). The picker sheets cover the middle of the photo while
they are up, which is all the colour beat needs.

Length: --plan now puts it at about 56 s with Matilda (intro 4.9, explainer 7.2, five app beats
of about 39.6, outro 4.5); takes 2 and 3, with one colour beat, cut to 51.4 and 51.5 s. The
dialog log measured the Gradient Map sheet at 420 x 564 pt and the Color Picker at 560 x 509 pt,
both inside the 1600 x 900 content and under 720 pt.

Takes (2026-12-06): take 1 at 5000 px froze on the Opacity slide (above), and the driver now
posts only a late tick's latest drag. Take 2's first attempt was spoiled by input; its second,
in the same launch, opened both pickers on the colours the first had set, so the typed hex
changed nothing on screen; the first beat now presses D first. Take 3 (a fresh launch) showed
the # field applying nothing until OK (the pickers stayed black and white under the typed hex)
and its one line saying "an orange" over the purple picker, so each picker is now a beat of its
own and Tab ends the field's editing before OK. Take 4 (a fresh launch) is the cut: each
picker showed its typed colour (the new swatch, the numbers, the hue strip) from the Tab to OK,
and the rail read purple over orange before the map opened. Five beats, history Initial State
→ New Gradient Map Layer → Layer Opacity, the owner's preferences unchanged, 53.1 s at −14.0
LUFS with peaks at −1.9 dBTP and no limiting.
"""

PURPLE = "2E1A47"   # the foreground: the shadows' colour
ORANGE = "F4A259"   # the background: the highlights' colour
OPACITY = 0.7       # the layer's opacity at the end: some of the photo's own colour comes back
SIZE = 1000


def card(title, footer, words):
    """A dr-gradmap overlay, centred across the 1920 x 1080 frame and in the 880 px above where
    a two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. The midtone,
    the shadow and the highlight drop to the gradient as the narration speaks `words`
    (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": "map", "title": title, "footer": footer, "size": SIZE,
             "from": "#" + PURPLE.lower(), "to": "#" + ORANGE.lower(),
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-gradmap", "props": props, "mark_words": words}


def picker(swatch, hex_digits):
    """A rail swatch's Color Picker sheet: open it, type the hex over the old value (a click
    leaves the caret after it, so cmd+A first), Tab, OK. The # field applies its value only when
    its editing ends (`sendsActionOnEndEditing`): take 3 typed the digits into a picker that
    kept showing black, so Tab ends the editing and the new swatch, the field and the numbers
    show the colour for about a second before OK. Never Return: in a sheet it presses OK."""
    return [
        {"action": "click", "target": {"rail": swatch}, "glide": 0.5, "settle": 0.1},
        {"action": "wait", "until": {"id": "picker-hex"}, "timeout": 5, "expect": 0.4,
         "settle": 0.3},
        {"action": "click", "target": {"id": "picker-hex"}, "glide": 0.5, "settle": 0.1},
        {"action": "key", "keys": "cmd+a", "settle": 0.1},
        {"action": "type", "text": hex_digits, "rate": 12, "settle": 0.2},
        {"action": "key", "keys": "tab", "settle": 0.9},
        {"action": "click", "target": {"button": "OK"}, "glide": 0.4, "settle": 0.4},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (snowy-peak.jpg is 2500 x 1662)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    snow = at(0.22, 0.55)    # the snow slope at the left, clear of the sheet
    forest = at(0.20, 0.86)  # the dark pines at the bottom left, clear of the sheet
    ramp = {"id": "gradient-map-ramp", "at": [0.5, 0.45]}  # the middle of the colour strip

    return [
        # One picker a beat: each runs about 4.5 s, and take 3's single line ("First, two
        # colours: a deep purple for the foreground, and an orange for the background.", 6.1 s)
        # had said "an orange" while the purple picker was still open.
        {
            "name": "Foreground colour",
            "zoom": False,  # the rail's swatches, then a sheet: keep the whole window
            "say": "First, two colours. Click the foreground swatch, and type a deep purple.",
            "steps": [
                # D resets the rail to black over white, with no chip: on a fresh launch it
                # changes nothing, and in a retake in the same launch (whose colours persist)
                # it makes each picker open on black or white again, so the typed hex shows a
                # change (take 2's second attempt opened both pickers on their colours).
                {"action": "key", "keys": "d", "settle": 0.3},
                {"cue": "foreground swatch", "lead": 0.5},  # the click lands on "swatch"
                *picker("foreground", PURPLE),
            ],
            "tail": 0.6,
        },
        {
            "name": "Background colour",
            "zoom": False,
            "say": "Then the background swatch, and an orange.",
            "steps": [
                {"cue": "background swatch", "lead": 0.5},
                *picker("background", ORANGE),
            ],
            # The swatches now read purple over orange, under the rail.
            "tail": 1.2,
        },
        {
            "name": "A grey map",
            "zoom": False,  # the sheet opens in this beat: keep the photo in the picture
            "say": "Choose Layer, New Adjustment Layer, Gradient Map. Black to white turns it "
                   "grey.",
            "steps": [
                {"cue": "Gradient Map.", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Gradient Map…"],
                 "settle": 0.3},
                # Smoothness carries an identifier already, so the wait needs no new one.
                {"action": "wait", "until": {"id": "gradient-map-smoothness"}, "timeout": 10,
                 "expect": 1, "settle": 0.3},
                {"cue": "Black to white", "lead": 0.3},
                {"action": "move", "target": ramp, "glide": 0.8, "settle": 0.3},
            ],
            # The first preview lands about a second after the sheet opens: hold the grey 2 s.
            "tail": 2.0,
        },
        {
            "name": "Foreground to Background",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Choose Foreground to Background from the ramp's Gradient menu: purple "
                   "shadows, orange highlights.",
            "steps": [
                {"cue": "Foreground to Background", "lead": 0.3},
                {"action": "choose", "target": {"id": "gradient-map-preset"},
                 "item": "Foreground → Background", "settle": 0.3},
                {"cue": "purple shadows", "lead": 0.2},
                {"action": "move", "target": {"canvas": forest}, "glide": 0.9, "settle": 0.2},
                {"cue": "orange highlights", "lead": 0.2},
                {"action": "move", "target": {"canvas": snow}, "glide": 0.8, "settle": 0.3},
            ],
            "tail": 2.0,  # hold the duotone
        },
        {
            "name": "Apply and soften",
            "zoom": False,  # the Layers panel's slider and the whole photo at once
            "say": "Apply it, then lower the layer's opacity to soften the look.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.6},
                # 100 -> 70 % is well past the driver's 10 pt nudge on the panel's slider.
                {"cue": "lower the layer's", "lead": 0.3},
                {"action": "slide", "target": {"slider": "OPACITY"}, "value": OPACITY,
                 "seconds": 1.2, "settle": 0.4},
            ],
            "tail": 2.2,  # hold the softened result, no longer dimmed by the sheet
        },
    ]


STORY = {
    "slug": "gradient-map",
    "format": "short",
    "pages": ["gradient-map"],  # the public-docs/screens pages it belongs on
    "photo": "snowy-peak.jpg",
    "captions": True,
    # The sheet (420 x 558 pt) is centred in the window: at 1600 x 900 the photo's left shows
    # beside it and the caption bar below it.
    "content": [1600, 900],
    "title": {
        "kicker": "ADJUSTMENT LAYERS",
        "title": "Gradient Map",
        "subtitle": "Turn every tone into a colour.",
    },
    "intro": "A gradient map recolours a photo by its tones.",
    "explain": [
        {
            "name": "Tone to colour",
            "say": "Brightness picks a place on the gradient: shadows take its left colour, "
                   "highlights its right.",
            "overlays": [card("GRADIENT MAP: TONE TO COLOUR", "BRIGHTNESS IN  ·  COLOUR OUT",
                              ["a place", "shadows", "highlights"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Gradient Map, in Doctored."},
    "youtube": {
        "title": "Gradient Map adjustment layers in Doctored",
        "description": "A quick tip: a Gradient Map adjustment layer turns each tone of a photo "
                       "into the colour at the same place on a gradient. Pick two colours with "
                       "the tool rail's swatches, choose Layer > New Adjustment Layer > Gradient "
                       "Map, pick Foreground → Background for a two-colour look, and lower the "
                       "layer's opacity to bring some of the photo's own colour back."
                       "\n\nPhoto: Drew Patrick Miller on Unsplash.",
        "tags": ["Doctored", "photo editing", "gradient map", "duotone", "adjustment layers",
                 "colour grading", "macOS"],
    },
}
