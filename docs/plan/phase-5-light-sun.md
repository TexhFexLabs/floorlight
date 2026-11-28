# Phase 5 – Light and sun

**Goal:**
- Lit lamps glow convincingly at low cost.
- The live sun throws cached shadows through the real windows.
- Dark and light blueprint themes are available.

Legend: see [phase 1](phase-1-foundation.md). The step-level plan is written when this phase starts.

---

## WP5.1 Lamp glow · branch `wp/5.1-glow`

### P5.1.1 Glow, decal and cone · M · 👤
- **Crates:** render.
- **Accept:**
  - Per lamp type:

    | Lamp type | Glow effect |
    |---|---|
    | sphere / floor lamp | billboard glow |
    | ceiling / pendant | floor decal |
    | spot | optional cone, as a translucent mesh |
    | LED strip | line glow |

  - Effects use additive blending and are drawn in one extra pass using instancing.
  - Glow colour and intensity come from the light state.
  - The bench house with 40 lamps on stays within the phase 1 orbit budget on the ZimaBoard (🧪).
  - Snapshot tests cover this.
  - 👤 The owner gives optics feedback on screenshots.
- **Deps:** P2.1.2

## WP5.2 Sun and shadows · branch `wp/5.2-sun`

### P5.2.1 Sun position · S
- **Crates:** core (`solar-positioning` 0.8, pinned).
- **Accept:**
  - The sun's azimuth and elevation are computed from HA `get_config` (lat, lon, elevation, time zone) and the house's `north_deg`.
  - Recomputation happens on a timer. The shadow map is invalidated only when the sun has moved by at least 1°.
  - Tests compare against NREL reference values for 3 locations and dates, within ±0.1°.
- **Deps:** P1.4.2

### P5.2.2 Shadow map · L · 👤 🧪
- **Crates:** render.
- **Accept:**
  - One directional light uses a 2048² depth map (1024² at Low quality) with 3×3 PCF.
  - The ceiling slabs flagged `shadow_only` cast shadows but are not drawn, so the sun reaches rooms only through window openings.
  - The shadow map is re-rendered only when it has been invalidated: by the sun moving at least 1°, by a geometry change, or by a door or window animation.
  - Below the horizon the shadow pass is skipped and a night ambient is used.
  - Snapshot tests at morning, noon and evening.
  - Orbit p95 stays within budget on the ZimaBoard, and the frames that re-render the shadow map are measured separately (🧪).
  - 👤 Optics check.
- **Deps:** P5.2.1, P1.5.4

## WP5.3 Themes and quality · branch `wp/5.3-themes`

### P5.3.1 Theme files, dark/light, auto switch · M · 👤
- **Accept:**
  - The `Palette` is loaded from built-in theme files: Blueprint dark and Blueprint light. User themes are imported through the settings.
  - Auto switching follows sunrise and sunset from the sun module. A manual choice in the settings overrides it.
  - egui visuals follow the theme.
  - Snapshot tests are done in both themes.
  - 👤 Optics check.
- **Deps:** P5.2.1, P1.6.3

### P5.3.2 Quality presets · S
- **Accept:**
  - Presets: Low, Medium, High and Auto. Each one sets MSAA (1× or 4×), the shadow map size (1024 or 2048) and the render scale (0.75–1.0).
  - Auto picks Low on the GL backend or V3D, and High otherwise. It steps one level down if orbit p95 exceeds the budget for 3 s.
- **Deps:** P5.2.2
