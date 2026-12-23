# Release highlights

One file per version, named `<version>.md` (for example `0.1.8.md`). The
release workflow puts its content at the top of the GitHub release notes,
under “本版更新 · What's new”, above the guide to the downloads that
`tools/write-release-notes.ps1` writes.

Write it before dispatching the release:

- for people who use the input method, not for contributors: say what changes
  for them, and give the number when there is one;
- each item in Simplified Chinese first, then the same in English on the next
  line as `<br><sub>…</sub>`;
- five or six items at most; the full change list follows automatically;
- say so when a download grew or an upgrade needs something from the user.

A version without a file is published without the section.
