# 0060. Design system v2: a clean, Vercel-like web-app style
- Status: Accepted (owner decision 2026-12-12, E1 B)
- Date: 2026-12-12
- Decided by: Owner (new Vercel-like style, every page rebuilt); Claude (tokens, components, shell layout)
- Supersedes: the look of [ADR 0040](0040-ui-design-system-on-egui.md) (glass "mission control"), the default themes of [ADR 0041](0041-themes-v2.md)/[ADR 0056](0056-themes-v3.md), and the backdrop blur of [ADR 0042](0042-scene-cache-and-backdrop-blur.md). egui as the only UI stack, the vector icons and the motion modes of ADR 0040 stay.

## Context
The owner found the 1.2 UI buggy, inconsistent and unlike a real web app. An audit (2026-12-12) counted about 400 bypasses of the design system (raw egui widgets, literal spacings, 33 font-size overrides, 12 control heights), four dialog systems, four form-row and nine list-row variants, seven ad-hoc breakpoints, and phone-layout bugs (clipped title, overlapping chrome, sheets over the tab bar, big black bars inside the HA Companion app).

## Decision
- [U] A new visual style modelled on the general feel of Vercel's dashboard: monochrome, hairline borders, solid surfaces, crisp Geist typography, generous whitespace. floorlight takes no assets or branding.
- [C] Tokens v3 (`ds::tokens`): type scale 12/13/14/16/20/24/32 with semibold headings and tight tracking; radii 6/12/16; spacing 4–48; control heights 28/32/40 (44 at Touch); content widths 1200/720/560; width-only breakpoints Phone < 640 ≤ Compact < 1024 ≤ Desktop; a `focus` colour (the theme's `info`) for keyboard focus rings.
- [C] Two new built-in themes, **Mono Dark** and **Mono Light**, become the defaults. The nine older themes stay selectable; a hub that names one keeps it.
- [C] No glass: floating panels over the 3D stage are a solid `panel` with a `line2` border and a soft shadow. The renderer's blur passes are no longer requested (`glass_rects` is always empty), which also removes their cost on phones and weak iGPUs. The scene cache stays.
- [C] Components gain the slots a web app needs (card header/description/action/footer, page scaffold, form and list rows, data table, modal stack, toast host, underline tabs); every screen uses them only. The spec is `docs/design/v2/README.md` (maintainer copy).

## Consequences
- Every screen changes its look; UI tests that matched v1 strings or positions (uppercase eyebrows, fixed heights) were adapted.
- Quality High no longer differs from Medium in the UI chrome (no blur).
- Theme files keep their format; the Mono themes are ordinary built-ins.
