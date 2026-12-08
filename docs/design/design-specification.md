# Prism Codebook: visual design proposal

Adopted on 2026-12-08 with app-icon direction 02, Graphite tile (decision 63 in `docs/DECISIONS.md`). Only the parts the program uses are kept here: the palette, the contrast measurements, the screen descriptions and two mock-ups of the Data tab. Since decision 64 the colours follow the other Prism tools (navy title strip, violet accent) rather than the blue palette below; the state meanings, icons and layouts described here still apply, and `app/ui/src/styles.css` holds the colours in use.

Prepared for Jason Wrench. December 8, 2026.

## Status and scope

This is a reviewable design and asset package, not a running application. The 13 screen mockups are exact 1440 × 900 PNGs with editable SVG sources. The 34 interface icons and three optional empty states are ready for implementation review. Three app-icon directions are supplied, each with a 1024 px SVG master, dedicated 16 and 32 px SVGs, and PNG exports at all eight requested sizes. The final app-icon choice is pending. Direction 02 is used provisionally in the screen proposals.

The design follows the attached brief. Existing screenshots and the original placeholder SVG were not supplied, so the book geometry is newly drawn from the written description. It has not been compared directly with the other Prism products. No third-party icon set or artwork is included.

## App-icon directions

| Direction | Character | Tradeoff |
| --- | --- | --- |
| 01 Open outline | Transparent open book, dark keyline, cool outline and warm text strokes | Closest to the described family. Small gradient details depend more on the background. |
| 02 Graphite tile | Same book on a flat #20232A rounded square | Recommended. A consistent background helps the bright strokes retain their character across light and dark desktops. |
| 03 Paper silhouette | Opaque white pages with the same gradient outline | More substantial book silhouette on dark surfaces; more white space on light surfaces. |

The master uses six rounded cells on the right page. Small variants use a simpler four-cell grid and two left-page strokes. No letters, embedded typefaces, raster images, scripts or external resources appear in the app icons. Keep the tile integral to Direction 02; do not add a second tile behind it. Native platform optical alignment and masking still need review in the actual Windows taskbar and Mac Dock.

Prefer the dedicated small drawings for 16 and 32 px exports. If the build pipeline generates all sizes from the 1024 PNG, configure its small-size overrides where supported. Otherwise review its generated 16/32 px results separately; they will not be identical to the supplied hinted variants.

## Layout and typography

The workspace retains a 76 px project header, 48 px tab row, 244 px variable navigator, 908 px centre workspace, 288 px details panel and 28 px status bar. The centre has 20 px horizontal gutters. Panels use restrained 6–8 px corner radii. No shadows or gradients sit behind text or data. The app icon supplies the small gradient accent; the active tab uses solid accessible blue.

The normal interface type size is 14 px. Dense grid values and secondary metadata use 12–13 px in these proposals, with a 24 px row height. Expose comfortable density with 30–32 px rows and allow text scaling. Main controls are 34 px high. Column labels use a monospaced face; numbers align right, text and IDs align left. Keep identifiers as text so 0001 remains 0001. The preview table is explicitly separate from working data.

Runtime fonts must use local system stacks:

```css
font-family: "Segoe UI", -apple-system, BlinkMacSystemFont, sans-serif;
font-family: Consolas, Menlo, monospace;
```

No fonts are shipped or downloaded. The exported review images use the rendering machine's installed fallback fonts, so line breaks should be checked on Windows and macOS during implementation. Font sizes, spacing, and structure are editable in the source generator and SVGs.

## Large data tables

- Virtualize rows and columns independently. At 100,000 rows and 500 columns, render the visible window plus a small overscan, never all 50 million cells.
- Freeze the header, row index and chosen ID column. Preserve scroll position and cell focus when previews open or a step is applied.
- Use stable variable IDs for focus, selection and saved widths. Display full names in the details panel; allow wrapping header labels up to two lines and expose full labels on both focus and hover.
- Keep a horizontal scroll bar, visible row/column range, and a keyboard-accessible jump-to-variable/jump-to-row command. Allow resizing, but offer keyboard resizing and reset width commands as well.
- Fetch profiles and previews away from the UI thread. Show progress and allow cancellation. Recheck the data revision before enabling Apply so a stale preview cannot be committed.
- Keep missing-cell symbols visible when the selected-column tint is present. A focused cell gets a separate outline, not a replacement background colour.

These are implementation requirements. This package contains no performance benchmark or virtualization implementation.

## Colour and state semantics

Hex tokens are provided in `palette.json`, `tokens.css` and the measured contrast report. Light mode retains #3B4FC4 as its accent. Dark mode uses #A4B0FF, slightly lighter than the initial accent, to maintain contrast on selected surfaces.

| State | Visual treatment | Text or symbol |
| --- | --- | --- |
| Declared missing code | Amber cell | Outlined minus-cell icon plus the original value, for example 99 |
| System missing | Grey cell | ∅ and the word Empty |
| Warning | Amber banner | Warning triangle, count and consequence |
| Error | Red banner and field boundary | Error circle, explicit reason and how to fix it |
| Success | Green summary | Check mark and a plain-language result |
| Selection | Blue fill and side marker | Selected text/checkbox state |
| Keyboard focus | Separate high-contrast outline | Visible on top of the existing state |

Colours do not carry the only meaning. Decorative separators may use the subtle line token; input boundaries use the stronger control token. Do not use the gradient as a text colour or a required state indicator.

## Accessibility implementation contract

The palette's specified text pairs are checked against 4.5:1, and meaningful boundaries, chart bars and focus outlines against 3:1. See `contrast-report.csv` for exact pairs and ratios. A static mockup cannot demonstrate WCAG conformance or keyboard behaviour. The following remain release checks in the implemented application:

- Use native controls or complete accessibility semantics. Decorative icons next to labels are hidden from assistive technology. Standalone icon-only controls, if introduced, require accessible names and tooltips.
- Tab visits controls in visual order. Arrow keys move between tabs. Space toggles a variable checkbox. Enter activates the current button. Escape closes popovers and restores focus to their trigger.
- Inside the grid, use one tab stop with arrow-key cell navigation, Home/End, Page Up/Page Down, and Ctrl+Home/Ctrl+End or platform equivalents. Tab leaves the grid without cycling through thousands of cells. Expose row/column counts and logical indices even while virtualized.
- Provide a frequency table for every chart, including histogram bins and counts. Announce the selected variable and whether codes are excluded. Charts must not depend on hover.
- Announce preview results and completed steps politely. Announce blocking errors with the linked invalid field. Keep an error visible until it is resolved. Move focus only when necessary and predictably.
- Give at least 24 × 24 px pointer targets, including small checkbox glyphs inside 24 px or taller row targets. Do not interpret the 14 px checkbox drawing as the whole target. Provide a comfortable-density option.
- Implement a 2 px focus outline with a 2 px offset, maintain at least 3:1 contrast, and prevent sticky headers or panels from obscuring focus. Avoid clipping outlines at panel edges.
- At 200% text size, preserve readable labels and operation. Let the data table scroll in two dimensions; reflow controls and collapse side panels when needed. Check 400% zoom/reflow where applicable and OS text-scale settings.
- Verify Windows high-contrast/forced-colour mode, reduced motion, and screen-reader operation with representative large datasets. Use the OS focus treatment if custom treatment becomes less legible.

Primary references used for these implementation targets, checked December 8, 2026:

- [WCAG 2.2](https://www.w3.org/TR/WCAG22/)
- [Non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast)
- [Target size, minimum](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum)

## Screen states and synthetic data

All people, responses, identifiers and file contents are fictional. `source/fictional-survey.csv` contains 200 reproducible example rows and 17 columns, including two derived outputs. `source/survey-wave-01.csv` contains only the 15 source columns. `source/frequency-tables.csv` supplies chart alternatives. The generator uses a fixed seed.

| Screens | State |
| --- | --- |
| Import, empty recipe | v1, 15 source variables; no applied steps |
| Data preview, error and merge warning | v2, 15 variables; code 99 declared missing |
| Recipe, Profile, Waves, Export, Share, Replay | v4, 17 variables; reverse code and scale mean added |

For trust_3, the source has 190 responses from 1 to 5, six codes of 99 and four empty cells. Valid-response counts for 1–5 are 20, 45, 43, 59 and 23. Reverse coding computes 6 minus the original valid response; both missing categories become empty in the derived column. The original retains its codes. The score requires at least four of five valid responses.

The profile's three quality checks refer to missing codes, 10 completion times below four minutes, and one constant-response pattern across the five trust items. These are review indicators, not proof that responses are invalid. The Waves and merge-warning screens depict separate illustrative comparisons: Wave 2 has 198 rows, while the merge preview compares a follow-up file against 200 source rows and reports 179 matches. Do not interpret those as the same operation.

Share applies masking to a separate copy. The mockup explicitly asks for review of small groups and unusual combinations. It does not promise that a copy is anonymous. Export and sharing do not transmit files; the user chooses a local destination.

## Handoff

1. Choose app-icon direction 01, 02 or 03 before treating it as final.
2. Use the individually named SVGs in `icons/`. All have a 16 × 16 viewBox, currentColor, a 1.5 px stroke and rounded caps and joins. Scale uniformly to 20 or 24 px. They contain geometry only, including the letter-like type and function marks.
3. Use `mockups/` for the 1440 × 900 PNGs and their matching editable SVGs. Read `screen-descriptions.md` for plain-text alternatives.
4. Validate actual keyboard, screen-reader, native-icon and large-data behaviour in the implementation. Those checks are not established by this visual package.
