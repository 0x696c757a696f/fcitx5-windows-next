# Getting Started

## Switch to Fcitx5

Press <kbd>Win</kbd> + <kbd>Space</kbd> and pick **Fcitx5**. From then on you can type in any app.

## Keys

| Key | What it does |
| :-- | :-- |
| <kbd>Shift</kbd> | Switch between Chinese and English. The code typed so far is committed |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> | Next input method, in the order of the Input Methods page |
| <kbd>1</kbd> – <kbd>9</kbd> | Pick the candidate with that number |
| <kbd>Space</kbd> | Pick the first candidate |
| <kbd>PageUp</kbd> / <kbd>PageDown</kbd> | Previous and next page |
| Arrow keys, <kbd>Home</kbd> / <kbd>End</kbd> | Move through the scroll layout |
| <kbd>Esc</kbd> | Cancel the current input |
| <kbd>F4</kbd> or <kbd>Ctrl</kbd> + <kbd>`</kbd> | Rime scheme menu |

Both switch keys can be changed in **Settings → Input Methods**, for example to Ctrl+Space, Ctrl+Shift+Space or Alt+Shift.

## Open Settings

Open **Fcitx5 Settings** from the Start menu (portable build: `Fcitx5 Settings.exe`). It has five pages:

| Page | What you do there |
| :-- | :-- |
| **Input Methods** | Add, order and remove input methods and set the default; change the switch keys; page size and layout; start at sign-in; apps without the input method; updates |
| **Appearance** | Light or dark, theme, candidate font and size, opacity |
| **Add-ons & Extensions** | Install, update, disable and remove plugins |
| **Rime** | Turn schemes on and off, download schemes and grammar models, import, sync, redeploy |
| **Advanced** | Options of Fcitx itself and of each addon |

Every change is saved and applied at once. There is no Apply button.

## Add an input method

1. Open **Settings → Input Methods** and choose **Add**.
2. The list shows the installed input methods. If the one you want is missing, install its plugin first under **Add-ons & Extensions** (see [Input Methods and Plugins](Input-Methods-and-Plugins.md)).
3. Use **Move up** to order them and **Make default** to choose which one is active when you switch to Fcitx5.

## Adjust the candidate window

- Layouts: automatic, vertical, horizontal, scroll and vertical text. The default is a horizontal scroll with 5 candidates per page.
- Label style, font, size and opacity are on the **Appearance** page.
- For themes, see [Themes](Themes.md).

## The taskbar icon

The input area of the taskbar shows the current input method and whether it is in Chinese or English mode. Right-click the icon to change the Rime scheme, redeploy or sync.
