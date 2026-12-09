"""AI agents in Doctored over MCP: Settings ▸ MCP's Copy MCP Command, then Claude Code, the
`claude` CLI, running in a terminal beside Doctored and editing the open photo with Doctored's
own tools, then the edits as ordinary History steps. A long feature video (issue #90; the
recording plan is DV-25).

The explainer draws the three ideas (graphics/dr-mcp.js). The app beats follow Doctored ▸
Settings… (SettingsWindowController.run: a modal card, its NSTabView `settings-tabs` with
Shortcuts, Models, MCP and Cloud) and MCPSettingsPane: the blurb, the helper's path
(`settings.mcp.helper`) and Copy MCP Command (`settings.mcp.copy`), which puts
AgentServer.mcpCommand's `claude mcp add --scope user doctored -- '<helper>'` on
Clipboard.pasteboard (the take's private one) and reads "Copied. Paste it into Terminal and
press Return." The line is not run: it would write the person's Claude Code configuration,
so the explainer shows it instead, and the take's Claude Code gets the same server from a
scratch --mcp-config (scripts/demo-video/terminal.py).

The terminal beats are the builder's own steps (DV-25): `terminal {type}` and `terminal
{key}` go through tmux to the Claude Code in the take's Ghostty, and `wait {until:
"terminal"}` waits for its turn to end ("esc to interrupt" gone), cut down to a few seconds
with a chip naming how long it took. Claude Code calls Doctored's tools through the take's
copy of the bundled doctored-mcp, which forwards each call over the take's scratch socket to
AgentServer.execute; every edit goes through performGroupedEdit, so each call is one undo
group and one History state. In rehearsals (2026-12-07, Opus 5.5 at medium effort) the first
request took 8-13 s (detect_horizon, then crop with its angle and suggested box, then a Curves
or Brightness/Contrast adjustment layer; it sometimes renders the canvas to look) and the
second 5-8 s (add_adjustment_layer, photo_filter, named Golden Hour). The narration names no
tool and quotes no reply, since the model chooses; Claude Code shows its calls folded
("Called doctored 4 times").

The photo is lifeguard-tilted.jpg (1500 x 1000, Fré Sonneveld on Unsplash, turned 3.5° for
the Crop video): a white lifeguard tower left of centre on a beach at dusk, the sea's horizon
tilting down to the right. The recorded region is 1280 x 720 pt (1.5 x at 1080p), centred
across the display unless another app's floating window is in the way (terminal.layout): the
terminal's 460 pt on its left (a 48 x 43 grid at 15 pt, its first seven rows above the
region), Doctored's 820 x 720 pt content on its right, where the fitted photo is about
470 x 310 pt between the tool rail and the 304 pt side panel. History (420 x 442 pt with its
title bar) is placed against the content's top right, over the side panel and the photo's
right edge. Take 1 used 1600 x 900 pt, and a media player's floating window at the display's
bottom right was recorded over the region's foot; 720 pt keeps the region above it.
"""

from pathlib import Path

FIRST = "Straighten the horizon, then add a little contrast."
SECOND = "Now add a warm Photo Filter layer named Golden Hour."
HISTORY = "History — lifeguard-tilted.jpg"
HISTORY_AT = [0.488, 0.0]  # x 400 pt: flush with the content's right edge, at its top
INPUT = {"terminal": [44, -1]}  # right of Claude Code's status line, under its input box
# Captions (1080-line units from the frame's centre): over the empty middle of the terminal
# while the Settings card covers Doctored, then under the photo on Doctored's canvas, clear
# of the terminal's transcript and its input line.
OVER_TERMINAL = {"x": -615, "y": 120, "width": 600}
UNDER_PHOTO = {"x": 153, "y": 375, "width": 660}


def card(stage, title, footer, words):
    """A dr-mcp overlay, its three stations lit on `words` (the builder's mark_words)."""
    return {"name": "dr-mcp", "props": {"stage": stage, "title": title, "footer": footer,
                                        "y": 190},
            "mark_words": words}


def terminal_turn(chip):
    """The Enter that sends the typed request, then the turn, cut to `keep` seconds once the
    beat's line is spoken."""
    return {"action": "wait", "until": "terminal", "timeout": 240, "expect": 15, "settle": 0.5,
            "cut": {"keep": 3.0, "chip": ["SHORTENED", chip]}}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (lifeguard-tilted.jpg is 1500 x 1000;
    the straightened crop is about 1358 x 906, so a canvas point after it is a share of that)."""
    middle = [round(1358 * 0.45), round(906 * 0.5)]
    return [
        {
            "name": "Settings, MCP",
            "zoom": False,  # a modal card: the whole region, all through
            "say": "Choose Settings, then MCP. Copy MCP Command copies the line that adds "
                   "Doctored to Claude Code.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "Choose Settings", "lead": 0.3},
                {"action": "menu", "path": ["Doctored", "Settings…"], "settle": 0.8,
                 "chip": {"x": 40, "y": 330}},  # over the empty terminal, not the card's tabs
                {"cue": "then MCP", "lead": 0.3},
                {"action": "click", "target": {"tab": "MCP"}, "glide": 0.8, "settle": 0.5},
                {"action": "move", "target": {"id": "settings.mcp.helper"}, "glide": 0.7,
                 "settle": 0.3},
                {"cue": "Copy MCP Command", "lead": 0.2},
                {"action": "click", "target": {"id": "settings.mcp.copy"}, "glide": 0.7,
                 "settle": 1.2},
            ],
            "caption": OVER_TERMINAL,
            "tail": 1.0,
        },
        {
            "name": "Claude Code, beside it",
            "zoom": False,
            "say": "Here it's set up already: Claude Code, in a terminal beside Doctored.",
            "steps": [
                {"action": "click", "target": {"button": "Done"}, "glide": 0.7, "settle": 0.4},
                {"cue": "Claude Code", "lead": 0.2},
                {"action": "move", "target": INPUT, "glide": 1.1, "settle": 0.3},
            ],
            "caption": OVER_TERMINAL,
        },
        {
            "name": "Ask in plain words",
            "zoom": False,
            "say": "Ask for an edit in plain words: straighten the horizon, then add a little "
                   "contrast.",
            "steps": [
                {"cue": "straighten the horizon", "lead": 0.5},
                {"action": "terminal", "type": FIRST, "rate": 14, "settle": 0.4},
                {"action": "terminal", "key": "Enter", "settle": 0.2},
            ],
            "caption": UNDER_PHOTO,
        },
        {
            "name": "It edits in Doctored",
            "zoom": False,
            "say": "Claude Code calls Doctored's tools, and each edit lands in the open window "
                   "as it goes.",
            "steps": [
                {"action": "move", "target": {"canvas": [round(width * 0.45), round(height * 0.5)]},
                 "glide": 1.2, "settle": 0.2},
                terminal_turn("Claude Code took {seconds:.0f} s"),
            ],
            "caption": UNDER_PHOTO,
        },
        {
            "name": "Level, with contrast",
            "zoom": False,
            "say": "The horizon is level, with the contrast on a layer of its own.",
            "steps": [
                {"action": "move", "target": {"canvas": middle}, "glide": 1.0, "settle": 0.5},
            ],
            "caption": UNDER_PHOTO,
            "tail": 1.2,
        },
        {
            "name": "A follow-up",
            "zoom": False,
            "say": "Then a follow-up: add a warm Photo Filter layer named Golden Hour.",
            "steps": [
                {"action": "move", "target": INPUT, "glide": 1.0, "settle": 0.2},
                {"cue": "add a warm", "lead": 0.5},
                {"action": "terminal", "type": SECOND, "rate": 14, "settle": 0.4},
                {"action": "terminal", "key": "Enter", "settle": 0.2},
            ],
            "caption": UNDER_PHOTO,
        },
        {
            "name": "Golden Hour",
            "zoom": False,
            "say": "The new layer shows in the Layers panel, by the name you gave it.",
            "steps": [
                terminal_turn("Claude Code took {seconds:.0f} s"),
                {"action": "move", "target": {"row": "Golden Hour"}, "glide": 1.0, "settle": 0.6},
            ],
            "caption": UNDER_PHOTO,
            "tail": 1.2,
        },
        {
            "name": "Each edit, one step",
            "zoom": False,
            "say": "Choose Window, History. Each edit Claude Code made is a step of its own, "
                   "like yours.",
            "steps": [
                {"cue": "Window, History", "lead": 0.3},
                # The panel opens against the window's right edge (or where one was last left)
                # and is set at the content's top right in the menu action's own pass (DV-21).
                {"action": "menu", "path": ["Window", "History…"], "settle": 0},
                {"action": "place", "window": HISTORY, "at": HISTORY_AT, "settle": 0.5},
                {"cue": "Each edit", "lead": 0.2},
                {"action": "move", "target": {"row": "Initial State"}, "glide": 0.9,
                 "settle": 0.3},
                {"action": "move", "target": {"row": -1}, "glide": 1.0, "settle": 0.3},
            ],
            "caption": UNDER_PHOTO,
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
            "caption": UNDER_PHOTO,
            "tail": 2.0,
        },
    ]


STORY = {
    "slug": "ai-agents-mcp",
    "format": "long",
    "pages": ["settings"],  # the public-docs/screens page that describes Settings ▸ MCP
    "photo": "lifeguard-tilted.jpg",
    "captions": True,
    # Settings ▸ MCP shows the helper's full path: the take's copy lives where it names no
    # person, a folder in the Mac's Shared folder (made fresh and removed afterwards). Joined
    # from its parts, since the tree's home-path check reads any `Users` path as a home.
    "app_folder": str(Path("/Users", "Shared", "Doctored Demo")),
    # Claude Code in a Ghostty left of the window, both in one 1280 x 720 pt region (DV-25).
    "terminal": {
        "region": [1280, 720],
        "width": 460,
        "font_size": 15,
        "claude_args": ["--append-system-prompt",
                        "Reply in at most two short sentences."],
    },
    # Chips over the canvas's top left, right of the terminal (1080-line units).
    "chip_at": {"x": 780, "y": 300},
    "title": {
        "kicker": "MCP",
        "title": "AI Agents in Doctored",
        "subtitle": "Claude Code edits your photo with Doctored's own tools.",
    },
    "intro": "Claude Code and other AI agents can edit your photos in Doctored, over MCP.",
    "explain": [
        {
            "name": "How it connects",
            "say": "An MCP client like Claude Code starts doctored-mcp, a helper inside the "
                   "app, which talks to Doctored over a local socket.",
            "overlays": [card("connect", "HOW IT CONNECTS",
                              "DOCTORED.APP  ▸  CONTENTS  ▸  HELPERS  ▸  DOCTORED-MCP",
                              ["An MCP client", "doctored-mcp", "talks to Doctored"])],
        },
        {
            "name": "Add it once",
            "say": "Settings, MCP, copies the line that adds it. Run it once in Terminal, and "
                   "Claude Code has Doctored's tools.",
            "overlays": [card("add", "ADD IT ONCE", "DOCTORED  ▸  SETTINGS…  ▸  MCP",
                              ["Settings, MCP", "Run it once", "Claude Code has"])],
        },
        {
            "name": "Its own tools",
            "say": "It edits with Doctored's own tools. It can render the canvas to see its "
                   "work, and every edit is one step in History.",
            "overlays": [card("tools", "DOCTORED'S OWN TOOLS", "WINDOW  ▸  HISTORY",
                              ["Doctored's own tools", "render the canvas", "every edit"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Claude Code and Doctored, over MCP."},
    "youtube": {
        "title": "AI agents in Doctored: Claude Code edits a photo over MCP",
        "description": "Doctored comes with doctored-mcp, an MCP helper that lets an AI agent "
                       "such as Claude Code edit your photos with Doctored's own tools. Copy "
                       "the command from Settings ▸ MCP, run it once in Terminal, then ask "
                       "Claude Code for an edit in plain words: here it straightens a horizon, "
                       "adds contrast and a warm Photo Filter layer named Golden Hour, and "
                       "every edit is an ordinary step in History that you can step back "
                       "through.\n\n"
                       "Photo: Fré Sonneveld on Unsplash.",
        "tags": ["Doctored", "photo editing", "MCP", "Model Context Protocol", "Claude Code",
                 "AI agent", "macOS"],
    },
}
