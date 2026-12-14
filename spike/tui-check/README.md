# tui-check (P0-5, done at the start of M4)

tui 0.5.0 (npm `latest`, 2026-12-11; the `1.0.0` on npm is an unrelated package from 2015) with
scriptc 0.5.2 on Node 26.

- `view.ts`: 6000 items 1–4 rows high in a `ScrollArea` drawn a window at a time (prefix sums of
  the heights, a binary search for the first item on screen); `j`/`k`/`home`/`end` move the
  selection and keep it in view. The area is `focusable: false` so the app's `keys` get the
  letters (letters arrive as `name: "char"`; `matchesShortcut` reads them).
- `npm test`: `createTestApp`, no terminal: the selection is on screen after 30 steps and at
  the end; a key and its frame well under 1 ms.
- `npm run build`: a native executable of 1.69 MB (1.48 MB stripped). It starts in a pty and
  takes keys.

`npm install` needs `npm install-scripts approve scriptc` once (scriptc fetches its native
compiler in a postinstall script).
