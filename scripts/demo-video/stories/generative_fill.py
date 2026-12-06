"""Generative Fill, from a marquee in the sky to a balloon on its own layer: the third feature
video (issue #90).

The explainer draws the three ideas (graphics/dr-genfill.js); the app beats then do them in
Doctored through the demo driver. Ellipse Select drags an oval in the open sky, feathered by
Select > Modify > Feather... (about 32 px). Edit >
Generative Fill... (GenerativeFillSheetController) takes the prompt, typed into
`generative-fill-prompt` one key at a time (`type`), and the provider pop-up
(`generative-fill-provider`) is set to Gemini. Generate (`generative-fill-generate`) closes the
sheet and runs GenerativeFillRun: the crop around the oval (twice its size on each axis where
the canvas allows, at the aspect of the provider's nearest native size), resampled to that
size, and a white-on-black mask of the oval go to Gemini with the prompt and the person's own
key, one request per picture, three pictures. The first lands on a new layer above the photo,
named after the prompt and masked by the oval; all three are kept as the layer's variations.
The run waits until that layer's row is in the Layers panel (`wait {until: {"eye": …}}`), and
the builder cuts that wait down to about 1.5 s (`cut`). Layer > Generative Variations... steps
to the next picture, and the layer's eye shows before and after.

The take reaches Gemini for real with COPIES of the owner's key and consent (`cloud`,
`take.lend_cloud`); every other provider stays on the dead port. Three pictures a take, about
$0.034 each (designs/neural-models.md). The key's Google AI Studio project needs billing: on
the Free Tier Gemini answers HTTP 429 with a zero quota for this model, and the take then
fails at the wait. Measured with a billed key, 2026-12-05: three pictures in 33 s at Gemini's
896 x 1152 native size.
"""

# "small": Gemini paints the whole crop and the oval keeps its middle, and take 3's balloon
# filled the oval, so the feathered edge cut its side away (2026-12-05).
PROMPT = "a small red hot air balloon"
SIZE = 760


def card(stage, title, footer=""):
    """A dr-genfill overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE, "prompt": PROMPT,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-genfill", "props": props}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (misty-hills.jpg is 1400 x 990)."""
    # The oval's bounds: open sky at the top left, above the far hills, with room round the
    # balloon for the feathered edge.
    top_left = [round(width * 0.15), round(height * 0.04)]
    bottom_right = [round(width * 0.43), round(height * 0.45)]
    middle = [(top_left[0] + bottom_right[0]) // 2, (top_left[1] + bottom_right[1]) // 2]
    return [
        {
            "name": "An empty sky",
            "say": "Here is a misty valley, under a big, empty sky.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"action": "move", "target": {"canvas": middle}, "glide": 1.4, "settle": 0.4},
            ],
        },
        {
            "name": "Select an area",
            "say": "Choose the Ellipse Select tool, and drag an oval where the new picture "
                   "should go.",
            # An oval, feathered in the next beat: take 2's rectangle showed its edge where
            # Gemini's sky came back lighter than the photo's (2026-12-05).
            "steps": [
                {"cue": "Ellipse Select", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Ellipse Select Tool"], "settle": 0.3},
                {"cue": "drag an oval", "lead": 0.3},
                {"action": "drag", "from": {"canvas": top_left}, "to": {"canvas": bottom_right},
                 "seconds": 1.3, "settle": 0.6},
            ],
        },
        {
            "name": "Soften the edge",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Feather its edge, so the new picture blends into the sky.",
            "steps": [
                {"cue": "Feather", "lead": 0.3},
                {"action": "menu", "path": ["Select", "Modify", "Feather…"], "settle": 0.7},
                # The slider is log10 of the radius: 1.5 is about 32 px.
                {"action": "slide", "target": {"slider": "Radius:"}, "value": 1.5, "seconds": 1.0,
                 "settle": 0.4},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.6},
            ],
        },
        {
            "name": "Describe it",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Choose Edit, Generative Fill, and describe what to add: a small red hot air balloon.",
            "steps": [
                {"cue": "Generative Fill"},
                {"action": "menu", "path": ["Edit", "Generative Fill…"], "settle": 0.8},
                {"cue": "describe what to add", "lead": 0.3},
                {"action": "click", "target": {"id": "generative-fill-prompt"}, "settle": 0.1},
                # Off the field, so the arrow does not cover the words as they appear.
                {"action": "move", "target": {"id": "generative-fill-provider"}, "glide": 0.5,
                 "settle": 0.1},
                # One key a character. Never Return here: it presses Generate (DV-15).
                {"action": "type", "text": PROMPT, "rate": 12, "settle": 0.6},
            ],
        },
        {
            "name": "Generate",
            "zoom": False,  # the sheet, then the progress panel over the window
            "say": "Set Provider to Gemini, and click Generate. Gemini paints three versions, "
                   "billed to your own key.",
            "steps": [
                {"cue": "Gemini", "lead": 0.5},
                {"action": "choose", "target": {"id": "generative-fill-provider"}, "item": "Gemini",
                 "settle": 0.3},
                {"cue": "click Generate", "lead": 0.3},
                {"action": "click", "target": {"id": "generative-fill-generate"}, "settle": 0},
                # Three requests, one after another: 33 s measured (2026-12-05). The run goes on
                # when the new layer's row appears, and the builder cuts the wait to 1.5 s once
                # the line is spoken. `expect` sizes the recording with room for a slow day.
                {"action": "wait", "until": {"eye": PROMPT}, "timeout": 240, "expect": 60,
                 "settle": 0.8,
                 "cut": {"keep": 1.5,
                         "chip": ["SHORTENED", "Three pictures from Gemini took {seconds:.0f} s"]}},
            ],
        },
        {
            "name": "On its own layer",
            "say": "The balloon lands on a new layer, named after the prompt and masked to the "
                   "selection. The photo underneath is untouched.",
            "steps": [
                {"action": "key", "keys": "cmd+d", "settle": 0.3},  # Deselect: no ants
                {"action": "move", "target": {"canvas": middle}, "glide": 1.0, "settle": 0.6},
                {"cue": "a new layer", "lead": 0.2},
                {"action": "move", "target": {"eye": PROMPT}, "glide": 1.0, "settle": 0.4},
            ],
        },
        {
            "name": "Choose a variation",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Every run keeps all its versions. Choose Layer, Generative Variations, and "
                   "step through them.",
            # Out to the third and back to the first: take 1 (2026-12-05) ended on its third
            # picture, a small dark balloon, and the before and after showed that one.
            "steps": [
                {"cue": "Generative Variations", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Generative Variations…"], "settle": 0.8},
                {"cue": "step through them", "lead": 0.3},
                {"action": "click", "target": {"id": "generative-variations-next"}, "settle": 1.3},
                {"action": "click", "target": {"id": "generative-variations-next"}, "settle": 1.3},
                {"action": "click", "target": {"id": "generative-variations-previous"},
                 "settle": 1.3},
                {"action": "click", "target": {"id": "generative-variations-previous"},
                 "settle": 1.3},
                {"action": "click", "target": {"button": "Done"}, "settle": 0.6},
            ],
            "tail": 0.4,
        },
        {
            "name": "Before and after",
            "say": "Hide the layer, and the sky is empty again. Show it, and the balloon is back.",
            "steps": [
                {"action": "move", "target": {"eye": PROMPT}, "glide": 0.8},
                {"cue": "Hide the layer", "lead": 0.3},
                {"action": "click", "target": {"eye": PROMPT}, "settle": 0},
                {"cue": "Show it", "lead": 0.3},
                {"action": "click", "target": {"eye": PROMPT}, "settle": 0.8},
            ],
            "tail": 1.2,
        },
    ]


STORY = {
    "slug": "generative-fill",
    "format": "long",
    "pages": ["generative-fill"],  # the public-docs/screens pages it belongs on
    "photo": "misty-hills.jpg",
    "cloud": ["gemini"],  # the take reaches Gemini with copies of the owner's key and consent
    "captions": True,
    "title": {
        "kicker": "GENERATIVE",
        "title": "Generative Fill",
        "subtitle": "Paint something new into a selection, on a layer of its own.",
    },
    "intro": "Generative Fill paints something new into a selection, from a short description. "
             "Here is how it works.",
    "explain": [
        {
            "name": "Select, then describe",
            "say": "Select an area, and describe what should be there. A cloud image model "
                   "paints it in, matching the picture around it.",
            "overlays": [card("describe", "SELECT  ·  DESCRIBE", "A PROMPT, OR NONE TO FILL FROM THE SURROUNDINGS")],
        },
        {
            "name": "Your key, your provider",
            "say": "It uses your own API key, from OpenAI, Gemini or fal. Only the area around "
                   "the selection, and the selection's shape, go to the one provider you choose.",
            "overlays": [card("send", "YOUR OWN KEY", "THE AREA AROUND THE SELECTION  ·  ITS MASK  ·  THE PROMPT")],
        },
        {
            "name": "A layer of its own",
            "say": "The result lands on a new layer, masked to the selection, so the photo "
                   "itself never changes. And each run keeps three versions to choose from.",
            "overlays": [card("layer", "A NEW MASKED LAYER", "THE PHOTO IS NEVER CHANGED")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Generative Fill, in Doctored."},
    "youtube": {
        "title": "Generative Fill in Doctored",
        "description": "Select an area, describe what to add, and Generative Fill paints it in "
                       "with a cloud image model, using your own API key from OpenAI, Gemini or "
                       "fal. Only the area around the selection and its mask are sent, to the "
                       "provider you choose. The result lands on a new layer masked to the "
                       "selection, and every run keeps three variations to choose from.\n\n"
                       "Photo: Andrew Ridley on Unsplash.",
        "tags": ["Doctored", "photo editing", "generative fill", "AI image editing", "Gemini",
                 "layers", "macOS"],
    },
}
