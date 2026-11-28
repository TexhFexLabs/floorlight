# 0027. Extensibility: compile-time only
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (compile-time only); Claude (extension points)

## Context
Contributors should be able to add device kinds, widgets, data sources and importers. floorlight must stay generic and fast.

## Options considered
- Declarative type files (data-defined device kinds): **the owner first chose this, then revised it**.
- Runtime plugins (WASM, dylib): rejected (SPEC §5 non-goal).
- [U] **Compile-time only: traits + registries + Cargo features** (chosen, after the revision).

## Decision
- [U] Extension happens only at compile time. There are no declarative type files and no runtime plugins.
- [C] Extension points:

  | Trait | Covers |
  |---|---|
  | `DeviceKind` | 3D representation, tap/long-press behaviour, panel |
  | `OverlayWidget` | overlay widgets |
  | `WidgetProfile` | widget profiles such as HydroNode |
  | `DataSource` | data sources |
  | `Importer` | importers |

- [C] Built-ins use the same traits.
- [C] Optional parts sit behind the features `hub`, `web-assets`, `import-sh3d` and `keyring`.

## Rationale
- Compile-time extension keeps one binary, avoids ABI and sandboxing work, and keeps hot paths monomorphic.
- Using the traits for built-ins proves the API.

## Consequences
- New device kinds need a Rust contribution and a release.
- A "visual type designer" is listed for phase 7+ editor comfort. It must fit within compile-time-only extension.
