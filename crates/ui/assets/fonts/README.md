# Fonts

Geist and Geist Mono by Vercel, under the SIL Open Font License 1.1 (`OFL.txt`).

- Source: <https://github.com/vercel/geist-font>, release **v1.9.2** (`geist-font-v1.9.2.zip`, folders `Geist/ttf/` and `GeistMono/ttf/`).
- Files (static TTF, unmodified):

| File | Weight | egui family (`ds::text::Weight`) |
|---|---|---|
| `Geist-Light.ttf` | 300 | `geist-300` |
| `Geist-Regular.ttf` | 400 | `geist-400`, `Proportional` |
| `Geist-Medium.ttf` | 500 | `geist-500` |
| `Geist-SemiBold.ttf` | 600 | `geist-600` |
| `GeistMono-Regular.ttf` | 400 | `mono-400`, `Monospace` |
| `GeistMono-Medium.ttf` | 500 | `mono-500` |

They replace egui's built-in fonts (P8.1.3, ADR 0040). To update, replace the files from a newer release and change the tag above.
