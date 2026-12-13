"""The Remove tool: two wind turbines brushed out of a road through the dunes (issue #90).

The explainer draws the three ideas (graphics/dr-remove.js); the app beats then do them in
Doctored through the demo driver. Tools > Remove Tool selects it (EditorViewController+Remove).
The options bar (EditorViewController+ToolOptions.removeClusters) holds Mode (`remove.mode`:
Model, the default, or Content-Aware), Size (`remove.size`), Sample all layers, Output
(`remove.output`: Current Layer or New Layer, labelled OUTPUT in the bar), Remove after each
stroke (`remove.aftereachstroke`, on by default) and the check mark and cross (`remove.apply`,
`remove.cancel`), enabled only while strokes are held. Mode and Output are OptionPopupControl
views, which a `choose` sets by their ids (DV-19); the story only points at them. A New Layer
output holds the fill alone (core remove_model.rs `composite`, over a transparent layer). Each
Remove job is waited for with `wait {until: "idle"}` (DV-19).

The stroke is not paint: RemoveSession draws it as a translucent blue line (half alpha) and at
mouse-up it becomes the hole of one job (RemoveStroke.start). The job's strokes stay on the canvas
as RemoveSession's running set, a paler blue (quarter alpha), until the completion that publishes
the fill clears them in the same turn, so the object never shows untouched between the mark and
the fill; a job that cannot finish gives them back as held strokes. In Model mode RemoveModelRun
runs MI-GAN 512 Places2 from the models store (`models`) on a square crop around the stroke, at
least 512 px and twice the stroke's longer side (core remove_model.rs `crop`), resampled to
512 x 512, and the core composites the fill back by the stroke's coverage only. The loaded model
is kept for the next job, but a launch's first Model job still loads it. With Remove after each
stroke off each stroke is held until the check mark (or Return) applies them all as one job and
one undo step.

Designed on road-turbines.jpg, 2896 x 1944 (Andrea Boldizsar on Unsplash, picsum 182). Checked
again over MCP in a background instance of a tagged copy of the Release app (2026-12-12, at
ad4cc1668): the small turbine's stroke (40 px) and the big turbine's three held strokes left clean
sky (renders looked at). The first job of the launch took 2.67 s on the copy's cold Core ML cache
(1.4 s measured warm on 2026-12-06), the next ones 0.12-0.16 s on the kept model. So the take's
first stroke shows its pale mark for 0.3-2.7 s, depending on whether an earlier take of the same
bundle id warmed Core ML's cache, and past DocumentJobs.panelDelay (0.75 s) the "Remove" panel
("Running the model…") shows over it until the fill lands; the wait follows it with `until`. The
road sign was left alone: removing it means rebuilding the bush behind it, and both modes smeared
it (#100).

Take 1 (2026-12-06): "Let go, and it's gone" was spoken over the untouched turbine, so the result
became a beat of its own inside the same focus. The 2026-12-06 takes showed each stroke vanish at
mouse-up and the turbine flash back until the fill landed, and the bar read "Sample all layers TO
Current Layer"; both are fixed (the running mark above, the OUTPUT label), and this retake points
at Output. Fit now leaves room for the zoom pill (27 % at 1280 x 720, 30 % before), so the focus
is 2.2 where it was 1.8 (2 kept the small turbine its old size, but reached past the photo's right
edge). The 2026-12-12 retake showed the running mark and fill land within 0.25 s, no progress panel.
"""

SIZE = 1000
# The brush is the tool's default 40 px: a little wider than the blades; the tower is about 22 px.


def card(stage, title, footer=""):
    """A dr-remove overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-remove", "props": props}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (road-turbines.jpg is 2896 x 1944);
    the strokes are designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 2896), round(y * height / 1944)]

    between = at(1300, 700)
    # The small turbine in one stroke: out along each blade and back to the hub (1714, 760),
    # then down the tower to the dune.
    small = [at(1653, 614), at(1722, 748), at(1867, 770), at(1720, 758), at(1657, 886),
             at(1718, 770), at(1726, 986)]
    # The big turbine in three held strokes: the tower, the left and upper blades through the
    # hub (904, 613), and the lower blade.
    tower = [at(912, 600), at(912, 1036)]
    blades = [at(670, 565), at(904, 613), at(1068, 462)]
    lower = [at(904, 613), at(984, 838)]
    return [
        {
            "name": "A road through the dunes",
            "say": "Here is a road through the dunes. Two wind turbines pull the eye away "
                   "from it.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"cue": "Two wind turbines", "lead": 0.3},
                {"action": "move", "target": {"canvas": between}, "glide": 1.4, "settle": 0.4},
            ],
        },
        {
            "name": "The Remove tool",
            # 40 px is the tool's default size (ToolOptions "remove"), so the beat points at the
            # field rather than typing the value it already holds (take 1 retyped 40 over 40).
            # Output is the pop-up the bar labels OUTPUT, after Sample all layers.
            "say": "Choose Tools, Remove Tool. Mode is Model, the default. Its size, 40 pixels, "
                   "is a little wider than a blade. Output puts the fill on the current layer, "
                   "or on a new one.",
            "steps": [
                {"cue": "Remove Tool."},
                {"action": "menu", "path": ["Tools", "Remove Tool"], "settle": 0.4},
                {"cue": "Mode is Model", "lead": 0.4},
                {"action": "move", "target": {"id": "remove.mode"}, "glide": 0.9, "settle": 0.3},
                {"cue": "Its size", "lead": 0.3},
                {"action": "move", "target": {"id": "remove.size"}, "glide": 0.7, "settle": 0.3},
                {"cue": "Output", "lead": 0.3},
                {"action": "move", "target": {"id": "remove.output"}, "glide": 0.8, "settle": 1.6},
                {"action": "move", "target": {"canvas": small[0]}, "glide": 1.0, "settle": 0.3},
            ],
        },
        {
            "name": "Brush over it",
            "zoom": False,  # the focus below holds the small turbine instead
            # At the window's fit (27 %) the small turbine is about 63 x 104 pt: zoom on the
            # stroke, held through the next beat, which shows the result. 2.2, not 2: at 2 the
            # zoom centred on the stroke reached 14 pt past the photo's right edge, a dark
            # band down the frame's right side (2026-12-12 retake).
            "focus": {"scale": 2.2, "beats": 2},
            "say": "Brush over the small turbine, blades and tower, and let go.",
            "steps": [
                {"cue": "Brush over", "lead": 0.2},
                {"action": "stroke", "points": small, "seconds": 2.6, "settle": 0.2},
                # The first job of a launch loads the model: 2.67 s over MCP on a cold Core ML
                # cache, 0.3 s on a warm one, the stroke's pale mark up until the fill lands and
                # the progress panel past 0.75 s; later jobs use the kept model (0.12-0.16 s).
                # The next beat's line starts once it lands.
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 2.5, "settle": 0.3},
            ],
        },
        {
            "name": "It's gone",
            "zoom": False,  # still inside the focus above
            "say": "It's gone, filled from the sky around it.",
            "steps": [
                {"action": "wait", "seconds": 2.4},
            ],
            "tail": 0.6,
        },
        {
            "name": "Hold the strokes",
            "zoom": False,  # keep the turbine and the options bar in the picture
            "say": "The big one is easier in pieces. Turn off Remove after each stroke, and "
                   "each stroke waits, in blue.",
            "steps": [
                {"cue": "Turn off", "lead": 0.3},
                # "state": the box is a toggle, and a retake in the same launch keeps the last
                # attempt's tool options (DV-17), so the click ensures it ends unchecked.
                {"action": "click", "target": {"id": "remove.aftereachstroke"}, "state": False,
                 "settle": 0.4},
                {"cue": "each stroke waits", "lead": 0.4},
                {"action": "stroke", "points": tower, "seconds": 1.2, "settle": 0.3},
                {"action": "stroke", "points": blades, "seconds": 1.4, "settle": 0.3},
                {"action": "stroke", "points": lower, "seconds": 0.9, "settle": 0.8},
            ],
        },
        {
            "name": "Apply them together",
            "zoom": False,  # the check mark is in the options bar, the result on the canvas
            "say": "Click the check mark, and all three go at once, as one undo step.",
            "steps": [
                {"cue": "check mark", "lead": 0.4},
                {"action": "click", "target": {"id": "remove.apply"}, "settle": 0.2},
                # 0.13 s over MCP on the kept model; the three marks stay, paler, until then.
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.3, "settle": 0.6},
                {"action": "move", "target": {"canvas": between}, "glide": 1.0, "settle": 0.6},
            ],
            "tail": 1.2,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole road in the picture
            "say": "Undo brings the turbines back, one at a time. Redo clears the sky again.",
            "steps": [
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 1.0},
                {"action": "key", "keys": "cmd+z", "settle": 0.2},
                {"cue": "Redo", "lead": 0.3},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0},
            ],
            "tail": 1.4,
        },
    ]


STORY = {
    "slug": "remove-tool",
    "photo": "road-turbines.jpg",
    "format": "long",
    "pages": ["remove-tool"],  # the public-docs/screens pages it belongs on
    "models": True,            # MI-GAN, from the read-only models store
    # Each attempt launches afresh on a cleared preferences domain: the 2026-12-12 retake's
    # second attempt kept the first one's Remove after each stroke off, so the small turbine's
    # stroke was held in blue under "It's gone" and only the check mark removed it.
    "relaunch": True,
    "captions": True,
    "title": {
        "kicker": "RETOUCH",
        "title": "The Remove Tool",
        "subtitle": "Brush over a distraction, and it's gone.",
    },
    "intro": "The Remove tool takes things out of a photo. Here is how it works, and how to use "
             "it.",
    "explain": [
        {
            "name": "Paint over it",
            "say": "Brush over anything you want gone. When you let go, Remove fills that spot "
                   "from the picture around it.",
            "overlays": [card("paint", "PAINT OVER IT", "LET GO, AND IT IS FILLED FROM AROUND IT")],
        },
        {
            "name": "A model on your Mac",
            "say": "In Model mode, a small inpainting model fills it, on your Mac. It looks at a "
                   "square around the stroke, and only the painted area changes. The model is "
                   "a one-time download, in Settings, Models.",
            "overlays": [card("model", "MODEL MODE", "A SQUARE AROUND THE STROKE  ·  NOTHING IS UPLOADED")],
        },
        {
            "name": "Held strokes",
            # One caption line per sentence: take 1's long second sentence wrapped to two lines
            # and covered the card's footer.
            "say": "Content-Aware mode fills from patches of the photo instead. Turn off Remove "
                   "after each stroke, and strokes wait. The check mark applies them together, "
                   "as one undo step.",
            "overlays": [card("hold", "HELD STROKES", "THE CHECK MARK OR RETURN APPLIES THEM")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's the Remove tool, in Doctored."},
    "youtube": {
        "title": "The Remove tool in Doctored",
        "description": "Brush over a distraction and the Remove tool fills it from the picture "
                       "around it. In Model mode a small inpainting model (MI-GAN) runs on your "
                       "Mac on a square around the stroke, and only the painted area changes; "
                       "Content-Aware mode fills from patches of the photo instead, and Output "
                       "puts the fill on the current layer or on a new one. With Remove "
                       "after each stroke off, several strokes wait in blue and apply together "
                       "as one undo step.\n\nPhoto: Andrea Boldizsar on Unsplash.",
        "tags": ["Doctored", "photo editing", "remove tool", "object removal", "inpainting",
                 "retouching", "macOS"],
    },
}
