# Doctored docs

The source of Doctored's documentation site, built with [Astro](https://astro.build)
and [Starlight](https://starlight.astro.build).

## Commands

Run from `public-docs/`:

| Command | Action |
| :--- | :--- |
| `npm install` | Install dependencies |
| `npm run dev` | Start the dev server at `localhost:4321` |
| `npm run build` | Build the production site to `./dist/` |
| `npm run preview` | Preview the built site |
| `npm run astro ...` | Run CLI commands like `astro add`, `astro check` |
| `node scripts/import-screens.mjs <out dir>` | Import the screens runner's captures into `src/assets/screens/` |
| `python3 ../scripts/demo-video/pages.py` | Rewrite the video pages and their thumbnails from the feature-video catalog (see "Videos") |

Pages are `.md`/`.mdx` files under `src/content/docs/`; each one is a route named
after its path. Images go in `src/assets/`, static files in `public/`.
`screens/` holds the screen files (the screenshots' scripts and alt text) and
`src/assets/screens/` the import's output.

## Theme

The site wears the **Boppa Llewyn** design system, the one the company website and
every app's documentation share, so this site and Frame Job's (`docs/site/` in the
Frame Job repository) look like one family: Geist for text and Geist Mono for
eyebrows, code, keys and versions, with no serif anywhere; neutral greys with the
logo green as the one accent; 6, 10 and 16 px corners; hairlines between things,
and shadows only on cards and the screenshot window. The header carries the
company mark, three toy blocks, with **Boppa Llewyn / Doctored** after it, where
"Doctored" is the app's wordmark with its coral pulse.

The light look is **Neutral Light** and the dark look **Neutral Dark**, the pair
the design system recommends. `tokens.css` also carries its three alternate
palettes (Cream & Coral, Field Green, Monochrome) for comparison; nothing switches
to them. Changing the palette means changing its two look blocks in `tokens.css`
and nothing else. The design handoff is `designs/design_handoff_docs_theme/` in
the Frame Job repository; the wordmark comes from the company website's
`designs/design_handoff_product_wordmarks/`.

| Where | What |
| :--- | :--- |
| `src/styles/tokens.css` | The design system's `--bl-*` tokens (colour, shadow, spacing, radius, font), copied whole from the handoff: Neutral Light under `[data-theme='light']`, Neutral Dark under `[data-theme='dark']`, the alternates at the end. Copy a new version in whole rather than editing a value. |
| `src/styles/custom.css` | The theme, shared rule for rule with Frame Job's `boppa-llewyn.css`: the tokens mapped onto Starlight's `--sl-*` properties, then the parts the properties cannot reach. Only the comments that name a site differ, and Frame Job's has one more rule, for the screenshot on its splash. Change it in both sites together. Unlayered, so it wins over every Starlight cascade layer. |
| `src/styles/doctored.css` | This site's own rules, drawn with the tokens: `Shot`, keys that never break, wide tables that scroll in their own box on a phone, and the splash's opening paragraph. |
| `src/fonts/font-face.css` | `@font-face` rules for Geist and Geist Mono, split by `unicode-range`. |
| `public/fonts/` | Self-hosted variable WOFF2 (the `latin` and `latin-ext` subsets from Google Fonts). Licence: `public/fonts/OFL.txt`. |
| `src/assets/boppa-llewyn-blocks.svg` | The company mark in the header. `src/assets/doctored-1024.png`, the app icon, is the splash's hero image, and `public/favicon.png` stays the Doctored icon, because the tab belongs to the product. |
| `src/assets/doctored-wordmark.svg` | Doctored's wordmark: the name in outlined Geist 650 at −0.04em with the coral pulse. The same artwork as the company website's; never retype it, recolour the pulse or retrack it, and below a 14 px font size use the name in text. |
| `src/components/` | The four Starlight overrides: `SiteTitle` (the mark, **Boppa Llewyn /**, the wordmark and a version badge), `ThemeSelect` (a two-state toggle), `PageTitle` (the eyebrow and the description), `Hero` (the eyebrow, and the wordmark when the title is the product's name). `ProductWordmark` inlines the wordmark so its letters take the text colour; the name beside it is hidden text for screen readers. `Shot` shows a screen in both looks. |
| `src/site.ts` | The badge's version, read from the repository's `VERSION` file when the site is built. |

`Shot` takes `frame` for a full-window capture (a `*.window` screen): it draws the
capture in a window frame with a title bar. Partial captures (sheets, panels)
stay unframed.

Every page may set an `eyebrow` in its frontmatter, the mono uppercase label
above the title. Without one, a page shows the name of the sidebar group it sits in.

Prefer the CSS over a new component override: unlayered CSS reaches almost
everything, and each override is a copy of Starlight's markup that has to be
checked again on an upgrade.

## Videos

The feature videos live outside the repository, in `~/devel/doctored-videos/`, whose
`catalog.json` (`scripts/demo-video/catalog.py` writes it) lists each one.
`python3 ../scripts/demo-video/pages.py` (or `--catalog <path>`) writes, from that catalog and
each video's captions, the files below. It leaves the page of a video that was built again but not
yet published as it is.

| Where | What |
| :--- | :--- |
| `src/content/docs/videos/<slug>.mdx` | One page per video whose `status` is `"ready"`: the description's first paragraph, the player, "In this video" (the chapters), "Transcript" (the narration, a paragraph per chapter) and "More videos" (the rest of its group). A video whose status changes loses its page. |
| `src/content/docs/videos/index.mdx` | Every ready video as a card, in sections (`GROUPS` in `pages.py`, which also orders the sidebar's Videos group). |
| `src/assets/videos/<slug>.jpg` | The thumbnail, 960 px wide. |

All three are generated: change the catalog or `pages.py`, then run it again. The pages use
`src/components/Video.astro` (the player and the chapters) and `VideoCard.astro` (a card in a
`dr-video-grid`), share `src/videos.ts`, and are styled by `src/styles/videos.css`, which the
two components import.

Where a video is published is recorded in each catalog entry's `hosting` (a re-run of
`catalog.py` keeps it). `python3 ../scripts/demo-video/publish.py` fills in `bunny`: it uploads
each ready video that has none to the Bunny Stream library with its captions, chapters and
thumbnail, then runs `pages.py`. With `--changed` it also replaces the videos that changed
(`--dry-run` lists what it would do, `--check` shows each one's state on Bunny). A replacement has
a new id, so once this site is live with the new pages, `--clean-up` deletes the old videos. While
that is under way `hosting` also holds `next` (uploaded, not ready) and `replaced` (to delete).
`youtube` is the owner's to fill in by hand. The shape:

```json
"hosting": {
  "bunny": { "library": "<Stream library id>", "video": "<video id>" },
  "youtube": "<video id, or its https://www.youtube.com/watch?v=… address>"
}
```

Either may be `null`. With `bunny` set the page embeds Bunny Stream's player
(`https://player.mediadelivery.net/embed/<library>/<video>`, with `autoplay` and `preload`
off), and each chapter is a button that reloads it at the chapter's start (`t`) and plays.
Without it the page shows the thumbnail, labelled "Video coming soon", and plain chapters.
With `youtube` set the page links "Watch on YouTube". A video built on an Unsplash photo
credits it under the player from the catalog's `credit`.
