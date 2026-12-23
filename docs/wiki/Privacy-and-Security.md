# Privacy and Security

## What you type

Nothing you type is ever sent anywhere.

- The parts that handle keys (`fcitx5-tsf.dll`, the input engine, the candidate window) have no network capability.
- Only a separate downloader can use the network, and it never receives keys, preedit text, candidates or commit history.
- There is no telemetry, no account and no cloud dictionary.

## When the network is used

Only when you ask, or when a feature you turned on needs it:

| When | Where | What |
| :-- | :-- | :-- |
| Checking for updates (daily by default; can be turned off) | GitHub Releases | Release metadata and the new version |
| Refreshing, installing or updating plugins | GitHub Releases | The plugin index and plugin packages |
| Downloading a scheme or grammar model on the Rime page | GitHub | The files of the scheme you chose |

GitHub's [privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) applies to those requests.

## How downloads are verified

- Every published file is listed in the release manifest, which carries both an Ed25519 and an ML-DSA-65 signature. Both must verify.
- The plugin index is signed the same way; an index with a bad or expired signature is rejected.
- Plugins and updates are verified first and switched on afterwards; when switching on fails, the previous state is restored.
- Each release page has the manual steps under "How to verify".

## Processes and rights

- The input method runs under your account and needs no administrator rights. Elevation is requested once for installing, for registering the input method and for installing an update.
- `fcitx5-tsf.dll` is loaded into every app that takes text input, so it is kept small: it hooks no input, writes to no other process, creates no remote threads and uses no network. A build check fails when such calls appear in the source.
- When something fails, keys pass through to the app unchanged; they are not swallowed and input does not hang.
- The downloader refuses to run elevated.

## Code signing

Releases are to be Authenticode-signed through SignPath; the policy is in the README under [Code signing policy](https://github.com/0x696c757a696f/fcitx5-windows-next#-code-signing-policy). Pre-releases before that carry no Authenticode signature, so SmartScreen warns about an unknown publisher.

## Games and anti-cheat

This project does not hide itself and does not work around anti-cheat. When a game refuses to load it, the game falls back to plain keyboard input. See [Games and anti-cheat](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/docs/anti-cheat-compatibility.md).

## Reporting a security problem

Report it privately as described in [SECURITY.md](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/SECURITY.md), not in a public issue.
