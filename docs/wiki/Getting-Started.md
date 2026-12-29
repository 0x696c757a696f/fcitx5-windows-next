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
| <kbd>Ctrl</kbd> + <kbd>`</kbd> | Rime scheme menu |

Both switch keys can be changed in **Settings → Input Methods**, for example to Ctrl+Space, Ctrl+Shift+Space or Alt+Shift.

## Open Settings

Open **Fcitx5 Settings** from the Start menu (portable build: `Fcitx5 Settings.exe`). It has six pages:

| Page | What you do there |
| :-- | :-- |
| **Input Methods** | Add, order and remove input methods and set the default; change the two switch keys |
| **Appearance** | Live preview of the candidate window; light or dark and the theme; layout and page size; candidate font, size and opacity |
| **Rime** | Turn schemes on and off, download schemes and grammar models, import, sync, redeploy |
| **Add-ons & Extensions** | Install, update, disable and remove plugins |
| **General** | Interface language, start at sign-in, apps without the input method, updates |
| **Advanced** | Options of Fcitx itself and of each addon |

Every change is saved and applied at once. There is no Apply button.

## Add an input method

1. Open **Settings → Input Methods** and choose **Add**.
2. The list shows the installed input methods. If the one you want is missing, install its plugin first under **Add-ons & Extensions** (see [Input Methods and Plugins](Input-Methods-and-Plugins.md)).
3. Use **Move up** to order them and **Make default** to choose which one is active when you switch to Fcitx5.

## Adjust the candidate window

Everything is on the **Appearance** page, and the preview at its top follows each change.

- Layouts: automatic, vertical, horizontal, scroll and vertical text. The default is a horizontal scroll with 5 candidates per page.
- Font, size and opacity.
- For themes, see [Themes](Themes.md).

## The taskbar icon

The input area of the taskbar shows the current state: the first character of the scheme or input method name (白 for 白霜拼音, 拼 for Pinyin, あ, 한), and A for English. An input method or Rime scheme that brings its own icon shows that icon instead. The icon is drawn for the scaling of the display the taskbar is on.

- Click the icon to switch between Chinese and English. Right-click it to change the Rime scheme, redeploy, sync, restart the input method or open Settings. If typing gets stuck, try **Restart input method** first.
- Hover over it to see the name of the input method and scheme.
- After you switch mode or scheme with a key or the menu, a small hint appears beside the caret for about a second, reading A or the scheme name. It does not appear when you switch windows. Turn it off under **Settings → General → Switch hint** if you do not want it.
