"""Curves as an adjustment layer: the first feature video (issue #90).

The explainer draws what a curve does; the app beats then do it in Doctored through the demo
driver: Layer > New Adjustment Layer > Curves… (EditorViewController.newAdjustmentLayerCurves)
opens CurvesAdjustmentSheetController, its curve points are dragged on CurveEditorView, the
Channel pop-up (`curves-channel`) switches channels, Apply commits, the Layers panel's
Opacity slider and eye dial it back and compare, and Layer > Adjustment Options… reopens it.
"""

IDENTITY = [[0, 0], [64, 64], [192, 192], [255, 255]]
S_CURVE = [[0, 0], [64, 40], [192, 216], [255, 255]]
FLAT = [[0, 0], [128, 128], [255, 255]]
RED_UP = [[0, 0], [128, 141], [255, 255]]
BLUE_DOWN = [[0, 0], [128, 115], [255, 255]]

PAPER, RED, BLUE = "#FBF8F1", "#FF6B5E", "#5EA2FF"
SIZE = 560
# The diagram centred on the 1920 x 1080 frame (dr-curve's box is size + 52 wide and
# size + 120 tall).
CENTRED = {"x": (1920 - SIZE - 52) / 2, "y": (1080 - SIZE - 120) / 2, "size": SIZE}


def spell(points):
    return " ".join(f"{x},{y}" for x, y in points)


def curve(color, start, end=None):
    return f"{color}:{spell(start)}" + (">" + spell(end) if end else "")


def diagram(title, curves, tween=None, fade_in=True, fade_out=True):
    """A dr-curve overlay; `tween` is (seconds into the clip, seconds long)."""
    props = dict(CENTRED, title=title, curves=";".join(curves), fade_in=fade_in, fade_out=fade_out)
    if tween:
        props["tween_start"], props["tween_frames"] = round(tween[0] * 30), round(tween[1] * 30)
    return {"name": "dr-curve", "props": props}


def drag(input, output, seconds=1.0, settle=0.5):
    """Presses the current curve at `input` (adding a point there) and drags it to `output`.
    The press names the input alone: every edit moves the curve elsewhere too."""
    return {"action": "drag", "from": {"curve": [input]}, "to": {"curve": [input, output]},
            "seconds": seconds, "settle": settle}


def beats(width, height):
    """The app beats, for a photo of this size in pixels."""
    return [
        {
            "name": "A flat photo",
            "say": "Here is a flat photo. The mist is grey, and the shadows are weak.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"action": "move", "target": {"canvas": [round(width * 0.3), round(height * 0.62)]},
                 "glide": 1.4, "settle": 0.4},
            ],
        },
        {
            "name": "Add a Curves layer",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Choose Layer, New Adjustment Layer, Curves. The adjustment sits on its own "
                   "layer, above the photo, so the photo's pixels never change.",
            "steps": [
                {"cue": "Curves."},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Curves…"],
                 "settle": 1.4},
                {"action": "move", "target": {"curve": [128, 128]}, "glide": 0.9},
            ],
        },
        {
            "name": "Shape an S curve",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Click the line to add a point, and drag it. Pull the shadows down, "
                   "then lift the highlights.",
            "steps": [
                {"action": "move", "target": {"curve": [64]}, "glide": 1.0},
                {"cue": "Pull the shadows"},
                drag(64, 40, seconds=1.1, settle=0.4),
                {"cue": "lift the highlights"},
                drag(192, 216, seconds=1.1, settle=0.6),
            ],
        },
        {
            "name": "Warm it, channel by channel",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Each colour channel has its own curve. Choose Red, and lift its middle a "
                   "little. Then choose Blue, and lower it.",
            "steps": [
                {"cue": "Choose Red", "lead": 0.6},
                {"action": "choose", "target": {"id": "curves-channel"}, "item": "Red",
                 "settle": 0.4},
                drag(128, 141, seconds=0.9, settle=0.4),
                {"cue": "Then choose Blue", "lead": 0.6},
                {"action": "choose", "target": {"id": "curves-channel"}, "item": "Blue",
                 "settle": 0.4},
                drag(128, 115, seconds=0.9, settle=0.6),
                {"action": "choose", "target": {"id": "curves-channel"}, "item": "RGB",
                 "settle": 0.5},
            ],
        },
        {
            "name": "Apply",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Apply, and the Curves layer joins the stack.",
            "steps": [{"action": "click", "target": {"button": "Apply"}, "settle": 0.8}],
        },
        {
            "name": "Dial it back",
            "say": "Too strong? Lower the layer's opacity, instead of redrawing the curve.",
            "steps": [
                {"cue": "Lower the layer", "lead": 0.4},
                {"action": "slide", "target": {"slider": "OPACITY"}, "value": 0.7,
                 "seconds": 1.3, "settle": 0.6},
            ],
        },
        {
            "name": "Before and after",
            "say": "Hide the layer to compare. This is before. And this is after.",
            "steps": [
                {"action": "move", "target": {"eye": "Curves"}},
                {"cue": "This is before", "lead": 0.3},
                {"action": "click", "target": {"eye": "Curves"}},
                {"cue": "And this is after", "lead": 0.3},
                {"action": "click", "target": {"eye": "Curves"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.2,
        },
        {
            "name": "Come back to it",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Reopen the curve at any time, from Layer, Adjustment Options. "
                   "The layer has a mask too, so you can paint where it applies.",
            "steps": [
                {"cue": "Adjustment Options"},
                {"action": "menu", "path": ["Layer", "Adjustment Options…"], "settle": 2.6},
                {"action": "click", "target": {"button": "Cancel"}, "settle": 0.6},
            ],
        },
    ]


STORY = {
    "slug": "curves",
    "format": "long",
    "pages": ["curves"],  # the public-docs/screens pages it belongs on
    "photo": "misty-hills.jpg",
    "captions": True,
    "title": {
        "kicker": "ADJUSTMENT LAYERS",
        "title": "Curves",
        "subtitle": "Reshape contrast and colour without touching a pixel.",
    },
    "intro": "Curves is the most precise tone control in Doctored. Here is what a curve does, "
             "and how to use one as an adjustment layer.",
    "explain": [
        {
            "name": "Reading a curve",
            "say": "A curve maps input brightness, left to right, to output brightness, bottom "
                   "to top. A straight diagonal changes nothing.",
            "overlays": [diagram("RGB", [curve(PAPER, IDENTITY)], fade_out=False)],
        },
        {
            "name": "An S curve adds contrast",
            "say": "Pull the shadows down and lift the highlights, and the S shape adds "
                   "contrast across the whole picture.",
            "overlays": [diagram("RGB", [curve(PAPER, IDENTITY, S_CURVE)], tween=(1.2, 1.8),
                                 fade_in=False, fade_out=False)],
        },
        {
            "name": "One curve per channel",
            "say": "Each colour channel has a curve of its own. Lifting red and lowering blue "
                   "warms the picture.",
            "overlays": [diagram("RGB + RED + BLUE", [
                curve(PAPER, S_CURVE), curve(RED, FLAT, RED_UP), curve(BLUE, FLAT, BLUE_DOWN),
            ], tween=(1.4, 1.8), fade_in=False)],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Curves, in Doctored."},
    "youtube": {
        "title": "Curves adjustment layers in Doctored",
        "description": "What a tone curve does, and how to add a Curves adjustment layer in "
                       "Doctored: an S curve for contrast, per-channel curves to warm a photo, "
                       "opacity to dial it back, and a before and after.",
        "tags": ["Doctored", "photo editing", "curves", "adjustment layers", "macOS"],
    },
}
