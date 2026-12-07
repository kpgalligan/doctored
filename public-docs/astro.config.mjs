// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

// https://astro.build/config
export default defineConfig({
	integrations: [
		starlight({
			title: 'Doctored',
			description: 'Documentation for Doctored, a native macOS raster image editor.',
			// The header shows the company mark, Boppa Llewyn's three blocks, with "Boppa Llewyn /
			// Doctored" after it (SiteTitle.astro). The Doctored icon stays the splash's hero image
			// and the favicon, because the tab belongs to the product.
			logo: { src: './src/assets/boppa-llewyn-blocks.svg', alt: 'Boppa Llewyn' },
			favicon: '/favicon.png',
			social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/kpgalligan/doctored' }],
			// The Boppa Llewyn design system, as on Frame Job's site. The @font-face rules load first
			// so the families are declared before the theme asks for them; tokens.css holds the
			// system's --bl-* tokens (Neutral Light and Neutral Dark), custom.css maps them onto
			// Starlight, and doctored.css styles this site's own components with them.
			customCss: [
				'./src/fonts/font-face.css',
				'./src/styles/tokens.css',
				'./src/styles/custom.css',
				'./src/styles/doctored.css',
			],
			head: [
				// The two faces above the fold, Geist and Geist Mono (the header's version badge and
				// the page eyebrow are mono). Only the `latin` subsets are preloaded; `latin-ext` is
				// fetched on demand by unicode-range.
				{
					tag: 'link',
					attrs: {
						rel: 'preload',
						href: '/fonts/Geist-Variable-latin.woff2',
						as: 'font',
						type: 'font/woff2',
						crossorigin: 'anonymous',
					},
				},
				{
					tag: 'link',
					attrs: {
						rel: 'preload',
						href: '/fonts/GeistMono-Variable-latin.woff2',
						as: 'font',
						type: 'font/woff2',
						crossorigin: 'anonymous',
					},
				},
				{ tag: 'link', attrs: { rel: 'apple-touch-icon', href: '/apple-touch-icon.png' } },
			],
			// `useStarlightUiThemeColors` makes the code-block chrome (frame, copy button, borders)
			// follow the theme's tokens instead of the syntax theme's. Starlight then sets the code
			// background, the active tab's background and the frame's shadow at theme level, which
			// beats anything here, so those three live in custom.css; the title bars, which it
			// leaves alone, are set here: `--bl-surface` with a `--bl-line` rule under them.
			expressiveCode: {
				themes: ['github-dark-default', 'github-light'],
				useStarlightUiThemeColors: true,
				styleOverrides: {
					borderRadius: '10px',
					borderColor: 'var(--sl-color-hairline-light)',
					// 14 / 22 px, the system's `code` style.
					codeLineHeight: 'calc(22 / 14)',
					frames: {
						editorTabBarBackground: 'var(--bl-surface)',
						editorTabBarBorderBottomColor: 'var(--bl-line)',
						terminalTitlebarBackground: 'var(--bl-surface)',
						terminalTitlebarForeground: 'var(--bl-ink-subtle)',
						terminalTitlebarBorderBottomColor: 'var(--bl-line)',
					},
				},
			},
			// The four places the theme's CSS cannot reach: the header lockup ("Boppa Llewyn /
			// Doctored" and its version badge), a two-state theme toggle, the eyebrow and
			// description around a page title, and the splash page's eyebrow and wordmark.
			components: {
				SiteTitle: './src/components/SiteTitle.astro',
				ThemeSelect: './src/components/ThemeSelect.astro',
				PageTitle: './src/components/PageTitle.astro',
				Hero: './src/components/Hero.astro',
			},
			sidebar: [
				// scripts/demo-video/pages.py writes videos/ and orders it (the index first).
				{
					label: 'Videos',
					collapsed: true,
					items: [{ autogenerate: { directory: 'videos' } }],
				},
				{
					label: 'Reference',
					items: [{ autogenerate: { directory: 'reference' } }],
				},
			],
		}),
	],
});
