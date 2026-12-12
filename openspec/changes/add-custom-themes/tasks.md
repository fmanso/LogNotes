# Tasks

## 1. Bridge palette and resolution

- [x] 1.1 Add the theme module in `lognotes-qt`: built-in token tables (pixel-identical), custom
      theme parsing from the `custom_themes` setting, resolution onto the base, density factors,
      luminance `isDark`, palette fingerprint, and the Light fallback with notice for an unknown id
      or corrupt JSON. Verify with unit tests citing the inheritance, fallback, density, and
      luminance scenarios.
- [x] 1.2 Thread the resolved theme through `journal.rs`: a `themes` JSON property on the model,
      effective font routing in `apply_font_family`, `save_custom_theme` /
      `delete_custom_theme` commands with contrast backstop validation, and ink + diagram derivation
      from the palette. Verify `make test` and the QML invokable scan.

## 2. QML

- [x] 2.1 Replace the hardcoded palette object with the resolved tokens; scale every `pixelSize`,
      padding, spacing, and radius through the density factor.
- [x] 2.2 Settings APPEARANCE Theme row, anchored picker with per-row previews, footer button
      naming the active theme, and `Ctrl+Shift+T` in the delegate.
- [x] 2.3 The editor sub-view: name, base, density, font token, grouped token rows with hex,
      swatch/`ColorDialog`, inherited marker and reset, preview, live contrast validation, and
      Esc-with-changes confirmation through `ThemedDialog`.

## 3. Board web

- [x] 3.1 `lognotesTheme`/`lognotesInit` take `{palette, isDark}`; new cards take stroke and
      background from the palette; saved elements are not recoloured. Rebuild `web/dist`.

## 4. Specs, docs, and verification

- [x] 4.1 Update the living specs (`custom-themes`, `sidebar-navigation`, `whiteboard-canvas`),
      `lognotes-qt/SPEC.md`, and `architecture.md` in the same commits as the code.
- [x] 4.2 Extend the live test: apply a custom theme from the picker flow, change density, save
      blocked by contrast, and screenshots in light, custom, and a different density. Adapt the
      theme-button steps to the picker flow (button keeps `objectName` `themeButton`).
- [x] 4.3 Run `make lint`, `make test`, `make livetest` (isolated `TMPDIR`, offscreen), and
      `make spec-coverage`; compare against the clean-`main` baseline measured first.
