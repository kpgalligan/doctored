"""The Assistant: two requests in plain words, each made with Doctored's own tools on the open
photo, then the steps in History. A long feature video (issue #90).

The explainer draws the three ideas (graphics/dr-assistant.js). The app beats follow View >
Assistant (EditorViewController.showAssistant: the right panel's Assistant tab,
AssistantPanelViewController). The request is typed into the message field
(`assistant.input`, the text view of AssistantInputField, where Return sends), which wraps and
grows from one line to five, so a whole request stays readable (the first cut's one-line field
had scrolled its start out of view), and sent with Send (`assistant.send`, a StickerButton).
The first Send starts the panel's helper (AssistantHelperSession: the bundled doctored-agent,
given the key APIKeyStore resolves and the model in AssistantModel, claude-opus-5-5 by
default), which streams one request per round straight to https://api.anthropic.com; no
Doctored server is between. An accepted Send sets the panel busy at once (the button reads
Stop, a spinner shows) and the helper's `turn_finished`, always the turn's last event, sets it
back to Send, so each request is waited for in two steps: until Stop is on screen, then until
Send is back (`wait {until: {"button": …}}`), the second cut down by the builder to a few
seconds with a chip naming how long the turn took. Between the two the pointer leaves the
button for the photo, so Stop is seen while the line names it. Each tool the model calls runs
in the app through AgentServer.execute on the panel's own document (the system prompt pins its
document_id), every edit through performGroupedEdit, which gives each call its own undo group,
so each edit is one History state, as the prompt tells the model; the panel prints one
"⚙ <tool> (<arguments>)" line for each call (AssistantToolCallText: keys sorted, nested values
as {…} and […], cut at 70 characters; the first cut printed nested arguments as broken
multi-line fragments such as `color = "#)`). `render` (a core tool, never behind tool search)
returns the canvas as a PNG, and the prompt asks the model to look before a visual edit and
again after it. Chat Settings (the panel's … menu) checks a typed key with one
GET /v1/models before it saves it (AssistantKeyCheck), and a key the API refuses (401) swaps
the message field for a sentence and a Chat Settings… button.

The take launches with the owner's saved key (`"assistant": True`: no dummy
ANTHROPIC_API_KEY, so APIKeyStore reads ~/Library/Application Support/Doctored/
anthropic_api_key, which no script opens), and the helper's per-response usage lines in the
take's log price it (work/assistant-usage.json, report.json's `assistant_usage`). Opus 5.5:
$4 input, $5 cache write, $0.20 cache read, $20 output per million tokens.

The model's answers vary, so the requests are ones any reasonable answer shows on screen (a
square crop around the cliff; a warmer photo with darker corners), the narration never quotes
its reply or names its tools, and History's last state is reached by position (`{"row": -1}`,
DV-24), since its name is the model's choice of tool. The pointer's marks after the crop are
in the square's own pixels: a square around the cliff has the cliff in its middle, whatever
its offset (the first cut aimed at the uncropped photo's cliff pixel and rested on the pines
right of it).

The photo is valley-pines-2500.jpg (2500 x 1666, Christian Joudrey on Unsplash): Cathedral
Rocks' granite cliff in the middle (x 0.38-0.70, y 0.11-0.62), pines on both sides, the Merced
River across the foot, a blue sky with high cloud. Fitted in the 1280 x 720 pt window, where
Fit keeps the picture 8 pt clear of the zoom pill, it is 31.7 % (about 792 x 528 pt), left of
the 304 pt side panel; the 1666 px square is 36.3 % (about 604 pt wide) in the middle, so the
History panel (420 x 442 pt with its title bar), placed against the window's top right,
covers only the side panel and a strip right of the square. Background check, 2026-12-12 (a
tagged copy of the Release app, dummy key, the Assistant tab shown through a workspace): those
two fits; the six panel ids, `{"button": "Send"}`, the transcript's `{"id", "at"}` and the
canvas marks resolve; the story's 23 runs parse; the MCP twins of the two answers the first
cut got (crop 1666 x 1666, a Photo Filter layer, a radial gradient fill as a vignette) render a
square, warmer photo with darker corners.
"""

FIRST = "Crop this to a square around the big cliff."
SECOND = "Now warm it up a little and add a soft vignette."
HISTORY = "History — valley-pines-2500.jpg"
HISTORY_AT = [0.671875, 0.0]  # x 860 pt: flush with the window's right edge, at its top
# Over the photo, left of the side panel (x 1464 px on): the default bar runs to x 1728 and
# covered the reply's lines in the transcript. Its box (the width plus 12 px a side) runs from
# x 288 to 1272 px: clear of the zoom pill beside the fitted photo's foot (to about x 280) and
# of the History panel's left edge (x 1290).
CAPTION = {"x": -180, "y": 410, "width": 960}


def card(stage, title, footer, words):
    """A dr-assistant overlay, its three stations lit on `words` (the builder's mark_words)."""
    return {"name": "dr-assistant", "props": {"stage": stage, "title": title, "footer": footer,
                                              "request": FIRST, "tools": "render,crop,render",
                                              "steps": "Crop,Warm,Vignette", "y": 190},
            "mark_words": words}


def send(seconds_chip, rest):
    """Send, then the turn: Stop shows as soon as Send is accepted, the pointer moves off the
    button to `rest` (a canvas pixel) so Stop is in view, and Send is back after the turn's
    last event. The second wait is cut to `keep` seconds once the line is spoken."""
    return [
        {"action": "click", "target": {"id": "assistant.send"}, "glide": 0.7, "settle": 0},
        {"action": "wait", "until": {"button": "Stop"}, "timeout": 30, "settle": 0},
        {"action": "move", "target": {"canvas": rest}, "glide": 0.9, "settle": 0},
        # A turn of a few rounds (look, edit, look again) takes 20-60 s; `expect` sizes the
        # recording with room for a slow one.
        {"action": "wait", "until": {"button": "Send"}, "timeout": 240, "expect": 60,
         "settle": 0.6,
         "cut": {"keep": 3.0, "chip": ["SHORTENED", seconds_chip]}},
    ]


def ask(text, cue):
    """Click into the message field, move off it so the arrow does not cover the words, and
    type one key a character from the narration's `cue` on. Never Return: it would send before
    the beat's Send click shows it."""
    return [
        {"action": "click", "target": {"id": "assistant.input"}, "glide": 0.9, "settle": 0.2},
        {"action": "move", "target": {"id": "assistant.transcript", "at": [0.55, 0.8]},
         "glide": 0.4, "settle": 0.1},
        {"cue": cue, "lead": 0.3},
        {"action": "type", "text": text, "rate": 14, "settle": 0.5},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (valley-pines-2500.jpg is
    2500 x 1666). The pointer waits out each turn on the pines and river below the cliff, so
    the next beat's move up to the cliff shows the result. After the crop the canvas is a
    square about the photo's height, so its marks are in the square's pixels: the cliff in its
    middle, a top corner the vignette darkens."""
    foot = [round(width * 0.5), round(height * 0.75)]  # on the uncropped photo
    square_cliff = [round(height * 0.5), round(height * 0.32)]
    square_corner = [round(height * 0.1), round(height * 0.1)]
    square_foot = [round(height * 0.5), round(height * 0.72)]
    return [
        {
            "name": "Open the Assistant",
            "zoom": False,  # the photo and the panel together, all through
            "say": "Choose View, Assistant. It opens in the side panel, beside your photo.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "View, Assistant", "lead": 0.3},
                {"action": "menu", "path": ["View", "Assistant"], "settle": 0.6},
                {"action": "move", "target": {"id": "assistant.transcript"}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "caption": CAPTION,
        },
        {
            "name": "Ask in plain words",
            "zoom": False,
            "say": "Click the message field, and ask: crop this to a square around the big "
                   "cliff.",
            "steps": [{"cue": "Click the message field", "lead": 0.3}] + ask(FIRST, "crop this"),
            "caption": CAPTION,
        },
        {
            "name": "Send",
            "zoom": False,
            "say": "Click Send. Send becomes Stop, and the panel lists each tool it uses.",
            "steps": [{"cue": "Click Send", "lead": 0.3}]
                     + send("The Assistant took {seconds:.0f} s", foot),
            "caption": CAPTION,
        },
        {
            "name": "The square",
            "zoom": False,
            "say": "It looked at the photo, cropped it to a square, and says what it did.",
            "steps": [
                {"action": "move", "target": {"canvas": square_cliff}, "glide": 1.0,
                 "settle": 0.6},
                {"cue": "says what it did", "lead": 0.2},
                {"action": "move", "target": {"id": "assistant.transcript", "at": [0.5, 0.75]},
                 "glide": 0.9, "settle": 0.4},
            ],
            "caption": CAPTION,
            "tail": 1.2,
        },
        {
            "name": "A follow-up",
            "zoom": False,
            "say": "A follow-up builds on it: now warm it up a little, and add a soft "
                   "vignette.",
            "steps": [{"cue": "A follow-up", "lead": 0.2}] + ask(SECOND, "now warm it up"),
            "caption": CAPTION,
        },
        {
            "name": "Send again",
            "zoom": False,
            "say": "Send it, and it gets to work.",
            "steps": [{"cue": "Send it", "lead": 0.3}]
                     + send("The Assistant took {seconds:.0f} s", square_foot),
            "caption": CAPTION,
        },
        {
            "name": "Warmer, darker corners",
            "zoom": False,
            "say": "The photo is warmer now, with darker corners.",
            "steps": [
                {"cue": "warmer now", "lead": 0.3},
                {"action": "move", "target": {"canvas": square_cliff}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "darker corners", "lead": 0.3},
                {"action": "move", "target": {"canvas": square_corner}, "glide": 0.8,
                 "settle": 0.6},
            ],
            "caption": CAPTION,
            "tail": 1.8,
        },
        {
            "name": "Each edit, one step",
            "zoom": False,
            "say": "Choose Window, History. Each change it made is a step of its own, like "
                   "any edit of yours.",
            "steps": [
                {"cue": "Window, History", "lead": 0.3},
                # The panel opens against the window's right edge (or where one was last left)
                # and is set at the window's top right in the menu action's own pass (DV-21).
                {"action": "menu", "path": ["Window", "History…"], "settle": 0},
                {"action": "place", "window": HISTORY, "at": HISTORY_AT, "settle": 0.5},
                {"cue": "Each change", "lead": 0.2},
                {"action": "move", "target": {"row": "Initial State"}, "glide": 0.9,
                 "settle": 0.3},
                {"action": "move", "target": {"row": -1}, "glide": 1.0, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 1.0,
        },
        {
            "name": "Before and after",
            "zoom": False,
            "say": "Click Initial State to see the photo as it was, and the last step to see "
                   "it now.",
            "steps": [
                {"cue": "Click Initial State", "lead": 0.3},
                {"action": "click", "target": {"row": "Initial State"}, "glide": 0.8,
                 "settle": 0},
                {"cue": "the last step", "lead": 0.3},
                {"action": "click", "target": {"row": -1}, "glide": 0.8, "settle": 0.8},
            ],
            "caption": CAPTION,
            "tail": 2.0,
        },
    ]


STORY = {
    "slug": "assistant",
    "format": "long",
    "pages": ["assistant-panel"],  # the public-docs/screens page it belongs on
    "photo": "valley-pines-2500.jpg",
    "assistant": True,  # the take reads the owner's saved Anthropic key (no dummy variable)
    "captions": True,
    "title": {
        "kicker": "ASSISTANT",
        "title": "The Assistant",
        "subtitle": "Ask in plain words, and it edits with Doctored's own tools.",
    },
    "intro": "The Assistant edits your photo from a request in plain words. Here's how it "
             "works.",
    "explain": [
        {
            "name": "Ask in plain words",
            "say": "Type what you want, in plain words. The Assistant works out the steps, "
                   "and makes them with Doctored's own editing tools, right on your photo.",
            "overlays": [card("ask", "ASK IN PLAIN WORDS", "VIEW  ▸  ASSISTANT",
                              ["plain words", "own editing tools", "right on your photo"])],
        },
        {
            "name": "It can look",
            "say": "It can look at the canvas, too: before an edit, to see what's there, and "
                   "after it, to check the result.",
            "overlays": [card("look", "IT CAN LOOK AT THE CANVAS", "THE RENDER TOOL",
                              ["look at the canvas", "before an edit", "after it"])],
        },
        {
            "name": "Your own key",
            "say": "It runs on your own Anthropic API key, checked in Chat Settings when you "
                   "save it. Requests go straight from your Mac to Anthropic, with no Doctored "
                   "server in between. And every edit it makes is one undo step.",
            "overlays": [card("key", "YOUR OWN KEY", "ASSISTANT  ▸  …  ▸  CHAT SETTINGS",
                              ["your own Anthropic", "straight from your Mac", "every edit"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's the Assistant, in Doctored."},
    "youtube": {
        "title": "The Assistant in Doctored: edit a photo in plain words",
        "description": "Ask Doctored's Assistant for an edit in plain words, and it makes it "
                       "with the app's own tools on the open photo. It can look at the canvas "
                       "before and after an edit, it runs on your own Anthropic API key "
                       "(Chat Settings checks the key when you save it) with no Doctored "
                       "server in between, and every edit it makes is one step in "
                       "History that you can undo.\n\n"
                       "Photo: Christian Joudrey on Unsplash.",
        "tags": ["Doctored", "photo editing", "AI assistant", "Claude", "natural language "
                 "editing", "macOS"],
    },
}
