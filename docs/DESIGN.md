# Dossier — design brief

Dossier is a personal control room, not a product. There is no landing page, no onboarding, no upsell surfaces.

## North star

Berth's Home screen: a dark window whose top third is a pixel-art, ordered-dither night landscape (sky, clouds, a lighthouse on a headland, sea). The landscape fades into the app background, and a centred composer sits on the seam asking "What should your agents work on?". Below it is a two-column grid of quiet widgets (Working now, Pull requests, Git activity, Running services, Recent areas, CI failures).

Everything else borrows from the other references:

- **Berth session view** for the agent thread: user prompt as a right-aligned pill, a collapsible "Working · read 3 files, started 2 helpers" line, a task-progress card above the composer, and a footer row for permission mode, model and context use. The status bar at the bottom reads "1 needs you · 3 working · Queued (3)".
- **ZeroLeaks** for the dark dashboard grammar: hairline grid, small `+` crosshairs at grid intersections, uppercase micro-labels, large light-weight numerals, tiny delta chips, monochrome with status dots.
- **Light references** (UniOps, the projects grid, TxtCart, listkit, the finance overview) for the light theme, card density, tables with chip columns, and hatched/striped "remaining" bars.

## Tokens

- Dark first; light theme is a full peer, toggled in Settings and following the OS by default.
- Neutral greys with one accent (Berth blue `#3b82f6`-ish) and status colours: green done, amber needs-you, red failed, blue running.
- Type: Inter for UI, JetBrains Mono for paths, branches, diffs and numbers in tables. Numerals use tabular figures.
- Radii are small (6–10px). Borders are 1px hairlines; elevation comes from surface tone, not shadow, in dark mode.

## Dither

- Charts use dither-kit (gradient / dotted / hatched variants, `bloom="low"` at most so it stays calm).
- The Home hero is drawn procedurally on a canvas with a Bayer 8×8 ordered dither at low resolution and scaled with `image-rendering: pixelated`, so no image assets ship and it can shift with the time of day (night, dawn, day, dusk).
- Avatars for agents and repos use DitherAvatar.

## Writing

Interface copy is short and plain. Longer explanatory copy uses full, flowing sentences, never stacked fragments.
