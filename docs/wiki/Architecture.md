# Architecture

## Processes

```mermaid
flowchart TB
    apps["Windows apps"]
    tsf["fcitx5-tsf.dll<br/>TSF boundary, loaded in every app"]
    launcher["fcitx5-launcher.exe<br/>process supervisor"]
    ui["fcitx5-ui.exe<br/>candidate window"]
    engine["fcitx5-engine.exe<br/>Fcitx5 Core + addons"]
    apps --> tsf
    tsf -- named pipe --> engine
    engine -- named pipe --> ui
    launcher -. starts and supervises .-> engine
    launcher -. starts and supervises .-> ui

    subgraph offpath["Outside the typing path"]
        direction LR
        settings["fcitx5-config<br/>Settings"]
        control["fcitx5-control<br/>command line"]
        pkg["fcitx5-package<br/>packages"]
        dl["fcitx5-downloader<br/>downloads"]
    end
```

| Component | Language | Job |
| :-- | :-- | :-- |
| `fcitx5-tsf.dll` | Rust | The entry for the Windows Text Services Framework (TSF). Hands keys to the engine over a per-user named pipe and writes the result back to the app |
| `fcitx5-launcher.exe` | Rust | Starts and supervises the engine and the candidate window; backs off on failure and pauses after repeated failures |
| `fcitx5-engine.exe` | Thin C++ adapter + Rust | Hosts Fcitx5 Core and the addons. All input behavior comes from Fcitx |
| `fcitx5-ui.exe` | Rust | Draws the candidate window with DirectWrite |
| `fcitx5-config.exe` | Rust | Settings |
| `fcitx5-control.exe` | Rust | Command-line control; Settings works through it too |
| `fcitx5-package.exe`, `fcitx5-downloader.exe` | Rust | Verify, install and roll back plugins and updates; the downloader is the only part with network access |

## Design choices

- **One TSF entry.** Windows sees one input method. Switching between Pinyin, Rime and Mozc is Fcitx's business; addons do not each register a Windows input method.
- **Input behavior is not rewritten.** Candidates, commits and scheme logic come from Fcitx5 Core and the upstream addons. This project does the Windows side.
- **Fail open.** When the engine does not answer or the pipe cannot be opened, keys go to the app unchanged.
- **A small typing path.** Settings, packages, updates and downloads are separate processes that never see keys or candidates.
- **Nothing runs while idle.** No polling: configuration changes arrive as file change notifications, and pipe threads are created on demand. CI holds budgets for idle threads, context switches and memory.
- **`unsafe` is forbidden in Rust by default.** Files that must call Windows APIs are listed one by one as exceptions, and a test checks the list.

## Budgets

CI measures these on every build and fails when one is exceeded.

| What | Budget |
| :-- | :-- |
| Key latency, 99th percentile | 16 ms |
| Engine threads while idle | 16 |
| Context switches of each resident process while idle | 2 per second |
| Private memory of the resident processes | 80 MiB |
| Rime first start | 2 s |

## Further reading

- [Product and architecture contract](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/docs/product-contract.md)
- [Requirements, decisions and budgets](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/docs/requirements.md) (Chinese)
- [Engine boundary](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/docs/engine-boundary.md)
- [Security model](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/SECURITY.md)
- [Engineering standards (AGENTS.md)](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/AGENTS.md)
