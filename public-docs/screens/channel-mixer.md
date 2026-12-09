```json screen
{"id": "channel-mixer", "title": "The Channel Mixer dialog", "fixture": "sky", "window": "editor",
 "steps": [{"ui": "open_sheet", "args": {"sheet": "channel_mixer"}},
           {"ui": "wait", "args": {"seconds": 1}}],
 "captures": [{"name": "sheet", "of": "sheet"}]}
```

The Channel Mixer dialog, editing the Red output. Preset reads Default, Output reads Red and
Monochrome is unchecked. The Red slider is at 100% and Green and Blue are at 0%, a Total readout
shows +100%, and Constant is at 0%. A paragraph says the Total turns orange above 100%, where bright
areas can clip to white, and that a negative weight can clip to black, and the Constant to black or
white, at any Total. The note total is advisory · one undo step sits beside Cancel and Apply.
