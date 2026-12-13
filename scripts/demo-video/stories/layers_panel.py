"""The Layers panel: rows and the eye, a multi-selection aligned and distributed with the Move
tool, a group made from it and folded away, the group's opacity, a position lock, and the
filter bar (issue #90).

The explainer draws a poster's layers as panel rows (graphics/dr-layers.js): the stack and a
group, aligning and spacing three circles, and the filter narrowing the list while the picture
stays as it is; the app beats then do each in Doctored through the demo driver. The take opens
the photo and builds the poster over MCP before it records (`setup`): three ellipse shape layers
named Red, Yellow and Teal at uneven heights and gaps, and a title text layer, MATCH DAY, on top,
which is the active layer when the take starts.

What the beats lean on (LayersPanelViewController.swift and its +Rows.swift, LayerCellView.swift,
EditorViewController+Groups.swift, +Arrange.swift, +Locks.swift, +ToolOptions.swift):
- Rows are top-first. A click on a row's kind line (`{"row"}`, DV-21) selects it; ⇧-click
  extends the table's selection and ⌘-click toggles a row (`allowsMultipleSelection`), and the
  row AppKit touched last is the primary. The eye (`{"eye"}`) toggles visibility.
- The Move tool's options bar (V) holds Align (`move.align`, six 26 pt segments in the core's
  DrAlign order: left, horizontal centre, right, top, vertical centre, bottom) and Distribute
  (`move.distribute`: horizontal, vertical spacing), reached as `{"id", "at"}` fractions of the
  control. With two or more layers selected Align moves each layer's content bounds to the
  union's edge or centre; Distribute keeps the outer two and makes the gaps equal (3+ layers).
  The bar spans the window, so at 1280 pt both clusters show before More.
- The footer's folder button, New Group (`groupLayers`, also Layer > New Group, ⌘G), wraps the
  selected layers in a group named "Group N", N the lowest number no layer's name uses
  (so this document's first group is Group 1), and makes the group active; a contiguous
  selection is grouped without a note. The group's chevron (`DisclosureView`) folds its rows
  away; the panel's Opacity slider (`{"slider": "OPACITY"}`, 0-1) acts on the whole selection,
  here the group, so its children fade together.
- Layer > Lock > Position toggles the position lock over the selection, and the row shows a
  closed outline padlock (a filled one for Lock All). A Move drag on a position-locked layer is
  refused at the press with an app-modal alert naming the layer (`refuseLockedEdit`: "Layer
  “MATCH DAY” has its position locked."), so the story shows alerts (`alerts: show`) and clicks
  its OK.
- The filter bar under Fill: a name field ("Filter by name") over a kind pop-up (All Kinds,
  Raster, Adjustment, Text, Shape, Fill, Group, Embedded) and a label pop-up. A filter never
  changes the document: while one is active the panel lists every match, a closed group's
  children included, and the count at the footer's right reads "Filtered N of M" (layers;
  matching group rows and the active layer, when the filter hides its row, on a second line).
  The title stays the active layer through both filter beats, so the count reads "Filtered 3
  of 5" then "Filtered 1 of 5", each over "editing MATCH DAY" (`updateLayerCount`): the blend
  mode, Opacity and the Layer menu still act on the hidden title. The count has no identifier,
  so the last beat rests the pointer on the top edge of the status bar's tool segment under
  it (`{"id": "status-tool", "at": [0.6, 0]}`), which takes no click and has no tooltip.

Four targets this story names came with it (DV-22): `{"disclosure": name}`, the chevron of
the group row with that name, and the ids `layers.group` (the footer's New Group button),
`layers.filter.kind` and `layers.filter.name` (the filter bar's kind pop-up and name field).

The photo is foggy-goal.jpg (Glen Carrie on Unsplash, picsum 886), 3264 x 2448: a football goal
at x 1360-1910, y 1510-1845 on a yellow-brown pitch, under thick grey fog that fills the picture
above y 1450, where the circles and the title sit. Checked over MCP in a background instance of
a renamed copy of the Release app (2026-12-12): the setup takes about 1 s (the title lands at
x 896-2296, y 238-418); align_layers vertical_center puts the three circles at y 730-1170,
distribute_layers horizontal moves Yellow from x 1020 to 1400, and group_layers names the
group Group 1 (the three 0.35 s together); an opacity write on the group re-composites in
0.11 s, move_layers on the position-locked title is refused by name, and find_layers lists
the three circles for kind shape and Red alone for "red". Every run parses (each with a bogus
last step), and wait {until} resolved every Layers target, `{"disclosure": "Group 1"}` and
`status-tool`. In that background window the panel's controls are 304 pt wide: the Opacity
and Fill sliders 177 pt, the name field 280 pt over two 138 pt pop-ups. In a 1280 x 720 content
the name field sits about 172-194 pt from the top, the first row's kind line at 259, the
footer and its count at 663-689 and the status bar's top edge at 701.
"""

PHOTO_SIZE = (3264, 2448)
DIAMETER = 440
# The three circles before Align and Distribute: at uneven heights, and the middle one much
# nearer the left one than the right. Vertical Centers puts all three on the union's middle
# (y 950, so 730-1170); Horizontal Spacing keeps Red and Teal and moves Yellow to x 1400.
CIRCLES = [("Red", "#E63946", 420, 560), ("Yellow", "#F4C430", 1020, 900),
           ("Teal", "#2A9D8F", 2380, 640)]
TITLE = {"text": "MATCH DAY", "font": "Helvetica Neue", "weight": 9, "size": 240,
         "color": "#1D3557", "x": 880, "y": 180}
GROUP = "Group 1"  # New Group's name: the document's first group


def setup():
    """The poster, built over MCP before the recording: each circle a named ellipse shape layer
    above the last, then the title on top (the active layer)."""
    calls = []
    for index, (name, fill, x, y) in enumerate(CIRCLES, start=1):
        calls.append({"tool": "add_shape_layer", "args": {
            "kind": "ellipse", "x": x, "y": y, "w": DIAMETER, "h": DIAMETER, "fill": fill}})
        calls.append({"tool": "set_layer_properties", "args": {"index": index, "name": name}})
    calls.append({"tool": "add_text_layer", "args": TITLE})
    return calls


def card(stage, title, footer, words):
    """A dr-layers overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall; each step of
    its stage starts on one of the narration's `words` (the builder's `mark_words`)."""
    size = 1000
    height = size * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": size,
             "x": (1920 - size - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-layers", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the design is foggy-goal.jpg's
    3264 x 2448."""
    def at(x, y):
        return [round(x * width / PHOTO_SIZE[0]), round(y * height / PHOTO_SIZE[1])]

    title = at(1600, 330)      # the title's middle, between MATCH and DAY
    rest = at(1630, 1340)      # fog under the aligned circles, above the goal
    return [
        {
            "name": "Rows",
            "zoom": False,  # the panel and the poster at opposite sides of the window
            # Take 1's "Its eye hides the layer, and shows it again" left the title hidden
            # for 0.7 s, take 2's "and a second click shows it again" for 1.6 s; this line
            # puts more than 2 s between the two clicks.
            "say": "Each layer is a row. Its eye hides the layer, and a second click on the "
                   "eye brings it back.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "Each layer", "lead": 0.3},
                {"action": "move", "target": {"row": "MATCH DAY"}, "glide": 1.0, "settle": 0.2},
                {"action": "move", "target": {"row": "Background"}, "glide": 0.8,
                 "settle": 0.1},
                {"cue": "Its eye", "lead": 0.6},
                {"action": "move", "target": {"eye": "MATCH DAY"}, "glide": 0.6, "settle": 0.1},
                {"action": "click", "target": {"eye": "MATCH DAY"}, "settle": 0},
                {"cue": "brings it back", "lead": 0.2},
                {"action": "click", "target": {"eye": "MATCH DAY"}, "settle": 0.6},
            ],
            "tail": 1.2,
        },
        {
            "name": "Select several",
            "zoom": False,
            "say": "Click Teal, then Shift-click Red to select all three circles.",
            "steps": [
                {"cue": "Click Teal", "lead": 0.3},
                {"action": "click", "target": {"row": "Teal"}, "glide": 0.8, "settle": 0.3},
                {"cue": "Shift-click Red", "lead": 0.3},
                {"action": "click", "target": {"row": "Red"}, "modifiers": ["shift"],
                 "glide": 0.7, "settle": 0.4,
                 "chip": {"text": "⇧-click  ·  extends the selection"}},
            ],
            "tail": 1.8,
        },
        {
            "name": "Align and distribute",
            "zoom": False,  # the options bar is at the top, the circles in the middle
            "say": "Press V for the Move tool, and align their vertical centers. Distribute "
                   "then evens out the gaps.",
            "steps": [
                {"cue": "Press V", "lead": 0.2},
                {"action": "key", "keys": "v", "settle": 0.3,
                 "chip": {"text": "V  ·  Move tool"}},
                {"action": "move", "target": {"id": "move.align", "at": [0.75, 0.5]},
                 "glide": 0.9, "settle": 0.1},
                {"cue": "align their", "lead": 0.2},
                {"action": "click", "target": {"id": "move.align", "at": [0.75, 0.5]},
                 "settle": 0.3, "chip": {"text": "Align Vertical Centers"}},
                {"action": "move", "target": {"canvas": rest}, "glide": 0.9, "settle": 0.2},
                {"cue": "Distribute", "lead": 0.4},
                {"action": "move", "target": {"id": "move.distribute", "at": [0.25, 0.5]},
                 "glide": 0.9, "settle": 0.1},
                {"action": "click", "target": {"id": "move.distribute", "at": [0.25, 0.5]},
                 "settle": 0.3, "chip": {"text": "Distribute Horizontal Spacing"}},
                {"action": "move", "target": {"canvas": rest}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 1.8,
        },
        {
            "name": "Group and fold",
            "zoom": False,
            "say": "The folder button puts them in a new group, and its arrow folds the group "
                   "to one row.",
            "steps": [
                {"cue": "The folder button", "lead": 0.3},
                {"action": "move", "target": {"id": "layers.group"}, "glide": 1.0,
                 "settle": 0.1},
                {"cue": "in a new group", "lead": 0.3},
                {"action": "click", "target": {"id": "layers.group"}, "settle": 0.3},
                {"action": "move", "target": {"row": GROUP}, "glide": 0.7, "settle": 0.2},
                {"cue": "its arrow", "lead": 0.3},
                {"action": "move", "target": {"disclosure": GROUP}, "glide": 0.5,
                 "settle": 0.1},
                {"cue": "folds", "lead": 0.1},
                {"action": "click", "target": {"disclosure": GROUP}, "settle": 0.5},
            ],
            "tail": 1.8,
        },
        {
            "name": "Group opacity",
            "zoom": False,
            "say": "Opacity on the group fades all three circles together.",
            "steps": [
                {"cue": "Opacity", "lead": 0.3},
                {"action": "move", "target": {"slider": "OPACITY"}, "glide": 1.0,
                 "settle": 0.1},
                {"cue": "fades", "lead": 0.3},
                # 1.0 -> 0.45: about 90 pt of the 177 pt slider; each tick re-composites the
                # 3264 x 2448 poster in about 0.1 s (an MCP opacity write measured 0.11 s).
                {"action": "slide", "target": {"slider": "OPACITY"}, "value": 0.45,
                 "seconds": 1.2, "settle": 0.3},
                {"action": "move", "target": {"canvas": rest}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 1.8,
        },
        {
            "name": "Lock",
            "zoom": False,  # the focus below holds the row instead
            # The padlock is a 14 pt glyph at the row's far right; the focus centres on the
            # click on the row's kind line ("presses": the last move rests where that click
            # left the pointer, so it logs no glide), and the clamp keeps the row's right end,
            # badge and all, in frame.
            "focus": {"scale": 1.5, "beats": 1, "on": "presses"},
            "say": "Select the title and choose Layer, Lock, Position: a padlock shows on its "
                   "row.",
            "steps": [
                {"cue": "Select the title", "lead": 0.3},
                {"action": "click", "target": {"row": "MATCH DAY"}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Layer, Lock, Position", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Lock", "Position"], "settle": 0.4},
                {"cue": "a padlock", "lead": 0.3},
                {"action": "move", "target": {"row": "MATCH DAY"}, "glide": 0.5,
                 "settle": 0.3},
            ],
            "tail": 1.6,
        },
        {
            "name": "Locked in place",
            "zoom": False,
            "say": "Now a drag is refused, and Doctored says which lock stopped it.",
            "steps": [
                {"cue": "a drag", "lead": 0.3},
                # Auto-select is off, so a Move drag anywhere moves the active layer: the
                # press is refused with an app-modal alert before any live edit opens.
                {"action": "drag", "from": {"canvas": title}, "by": [120, 0], "seconds": 0.6,
                 "glide": 1.2, "settle": 0.2},
                {"action": "wait", "until": {"button": "OK"}, "timeout": 10, "expect": 0.3,
                 "settle": 0.2},
                {"cue": "which lock", "lead": 0.3},
                {"action": "move", "target": {"button": "OK"}, "glide": 0.8, "settle": 1.4},
                {"action": "click", "target": {"button": "OK"}, "settle": 0.3},
            ],
            "tail": 0.8,
        },
        {
            "name": "Filter by kind",
            "zoom": False,  # the focus below holds the panel instead
            # The panel's 11 pt pop-ups and 10 pt count line are small at 1080p. One focus
            # holds both filter beats: its rests run from the name field (about 172 pt from
            # the content's top) to the status bar under the count (701), so 1.3 (554 pt of
            # the 720) keeps the filter bar, the rows and the count's two lines in frame.
            "focus": {"scale": 1.3, "beats": 2, "on": "moves"},
            # Inside that focus the footer's count sits at about y 975-1025 of the frame, and
            # the default bar (910-990, out to x 1740) hid its first letters (the take of
            # 2026-12-12): both filter beats lift the captions over the empty panel below the
            # rows and the canvas's pitch.
            "caption": {"y": 340},
            "say": "In the filter bar, choose Shape: only the circles are listed, even from "
                   "the folded group.",
            "steps": [
                {"cue": "In the filter bar", "lead": 0.3},
                {"action": "move", "target": {"id": "layers.filter.kind"}, "glide": 1.1,
                 "settle": 0.1},
                {"cue": "choose Shape", "lead": 0.3},
                {"action": "choose", "target": {"id": "layers.filter.kind"}, "item": "Shape",
                 "settle": 0.4},
                {"cue": "only the circles", "lead": 0.3},
                {"action": "move", "target": {"row": "Yellow"}, "glide": 0.8, "settle": 0.3},
            ],
            "tail": 1.6,
        },
        {
            "name": "Filter by name",
            "zoom": False,
            "caption": {"y": 340},  # above the count, as in "Filter by kind"
            # The explainer's filter card says a filter never changes the document; this line
            # names what the count's second line says instead (the take of 2026-12-07 kept
            # the count out of its focus and said "The document itself doesn't change.").
            "say": "Type a name to narrow it further. The count below still names the layer "
                   "you're editing.",
            "steps": [
                {"cue": "Type a name", "lead": 0.3},
                {"action": "move", "target": {"id": "layers.filter.name"}, "glide": 0.8,
                 "settle": 0.1},
                {"action": "click", "target": {"id": "layers.filter.name"}, "settle": 0.2},
                {"action": "type", "text": "red", "rate": 6, "settle": 0.3},
                # Rest on the one row left, inside the panel the focus holds: a rest on the
                # canvas would pull the focus's centre off the panel ("on": "moves").
                {"action": "move", "target": {"row": "Red"}, "glide": 0.8, "settle": 0.3},
                # Then just under "Filtered 1 of 5 / editing MATCH DAY": the top edge of the
                # status bar's tool segment, below the count's right-aligned lines.
                {"cue": "The count below", "lead": 0.3},
                {"action": "move", "target": {"id": "status-tool", "at": [0.6, 0]},
                 "glide": 0.9, "settle": 0.3},
            ],
            "tail": 1.8,
        },
    ]


STORY = {
    "slug": "layers-panel",
    "format": "long",
    "pages": ["layers-panel", "layers-panel-structure", "layers-panel-filtered",
              "layers-select-and-align"],
    "photo": "foggy-goal.jpg",
    "captions": True,
    # A 16 GB Mac's automatic working limit. The 2 GiB test pin would do now: crash recovery
    # estimates this grouped poster at about 160 MB to reopen and keeps it protected, and a
    # failed checkpoint no longer opens the Recovery window (take 1 of 2026-12-07 met both).
    "working_limit_gib": 8,
    # The lock beat's refusal is an NSAlert the run answers itself (DV-21).
    "alerts": "show",
    "setup": setup(),
    "title": {
        "kicker": "LAYERS",
        "title": "The Layers Panel",
        "subtitle": "Select, align, group, lock and filter, all from one panel.",
    },
    "intro": "The Layers panel is where a document's layers are arranged.",
    "explain": [
        {
            "name": "Rows and groups",
            "say": "Every layer is a row, the top row in front. Select a few, and New Group "
                   "gathers them into one folder.",
            "overlays": [card("stack", "THE LAYERS PANEL", "THE TOP ROW DRAWS IN FRONT",
                              ["Every layer", "Select a few", "New Group"])],
        },
        {
            "name": "Align and distribute",
            "say": "With several layers selected, the Move tool lines them up and spaces them "
                   "evenly.",
            "overlays": [card("align", "MOVE TOOL  ·  ALIGN  ·  DISTRIBUTE",
                              "TWO OR MORE LAYERS: TO THEIR UNION",
                              ["lines them up", "spaces them evenly"])],
        },
        {
            "name": "Filters",
            "say": "Filters narrow the list by kind or by name, and never change the document.",
            "overlays": [card("filter", "THE FILTER BAR", "IT CHANGES THE LIST, NEVER THE "
                              "DOCUMENT", ["by kind", "by name", "never change"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's the Layers panel, in Doctored."},
    "youtube": {
        "title": "The Layers panel in Doctored: select, align, group, lock and filter",
        "description": "A poster's layers in the Layers panel: the eye hides a layer, Shift-"
                       "click selects several, and the Move tool's options bar aligns their "
                       "vertical centers and evens out their spacing. New Group wraps them in "
                       "a group that folds to one row and fades with one Opacity slider. "
                       "Layer ▸ Lock ▸ Position keeps the title in place, and the filter bar "
                       "narrows the list by kind or by name without changing the document, "
                       "while the count still names the layer being edited."
                       "\n\nPhoto: Glen Carrie on Unsplash.",
        "tags": ["Doctored", "photo editing", "layers panel", "layer groups", "align layers",
                 "distribute", "layer lock", "layer filter", "macOS"],
    },
}
