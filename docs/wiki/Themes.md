# Themes

## Change the theme

Open **Settings → Appearance → Theme**: each theme is a small picture, and clicking one applies it; the preview at the top of the page changes at once. Twelve are built in, each with a light and a dark variant that follows **Appearance mode** (Windows by default).

![The twelve built-in themes](https://raw.githubusercontent.com/0x696c757a696f/fcitx5-windows-next/main/docs/assets/themes-en-light.png)

| Theme | Character |
| :-- | :-- |
| Default | White with a green highlight |
| Ink | Black and white, labels without dots |
| Azure | Blue highlight |
| Sakura | Pink |
| Nord | Nord colors, small corners |
| Amber | Warm cream background |
| Graphite | Neutral gray, no border |
| Celadon | Gray-green, circled labels |
| Cinnabar | Vermilion on paper, square corners |
| Indigo | Deep blue highlight |
| Lavender | Light purple, large corners |
| Sunset | Orange-red |

A theme sets colors and shape only. Layout, page size and font size are yours to set in Settings; a theme cannot change them.

## Install someone else's theme

1. Get a `theme.toml`.
2. Run `fcitx5-control --themes-import <path to theme.toml>`, or place it by hand at `<data folder>\themes\<theme id>\theme.toml`.
3. Go back to **Settings → Appearance** and pick it.

The data folder is `%LOCALAPPDATA%\Fcitx5` for an installed copy and the `data` folder inside the program folder for the portable build. `fcitx5-control.exe` is in the program's `bin` folder.

A theme is data only: it cannot run code and cannot contain images, URLs or file paths, and the file may be at most 512 KiB.

## Bring colors from Weasel or the Fcitx5 classic UI

```powershell
fcitx5-control --themes-convert <path to weasel.custom.yaml or theme.conf>
```

Each color scheme in the file becomes a theme of its own and shows up in the Appearance page.

## Write your own

Copy [`docs/theme-template.toml`](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/docs/theme-template.toml); every entry in it is commented (in Chinese). The smallest theme looks like this:

```toml
format_version = 1

[theme]
id = "my-theme"            # must match the folder name; lowercase letters, digits and . _ -
name = "My theme"
version = "1.0.0"
license = "MIT"

[common.candidate.geometry]
corner_radius_dip = 12.0
border_width_dip = 1.0
shadow = true

[common.candidate.label]
style = "dot"              # plain | dot | paren | bracket | circled

[light.candidate.colors]
background = "#FFFFFF"
border = "#D4D4D8"
candidate_text = "#18181B"
label_text = "#71717A"
comment_text = "#71717A"
preedit_text = "#18181B"
selected_background = "#16A34A"
selected_candidate_text = "#FFFFFF"
selected_label_text = "#FFFFFF"

[dark.candidate.colors]
background = "#1F1F1F"
border = "#3F3F46"
candidate_text = "#FAFAFA"
label_text = "#A1A1AA"
comment_text = "#A1A1AA"
preedit_text = "#FAFAFA"
selected_background = "#16A34A"
selected_candidate_text = "#FFFFFF"
selected_label_text = "#FFFFFF"
```

Colors are `#RRGGBB` or `#RRGGBBAA`. You can name colors in `[palette]` and refer to them as `"${name}"`. Anything you leave out takes its default.

## Check it

```powershell
fcitx5-control --themes-check <path to theme.toml>
```

This checks the format and the contrast. The contrast floors are:

| Text | Against its background, at least |
| :-- | :-- |
| Candidate text, selected candidate text | 4.5 : 1 |
| Labels, comments, preedit text | 3.0 : 1 |
| Selection background against the window background | 3.0 : 1 |

A theme below these is not loaded: Settings shows the reason and the candidate window uses the default look.

## Other commands

| Command | What it does |
| :-- | :-- |
| `--themes-list` | List built-in and installed themes |
| `--themes-detail <id>` | Show the details of one theme |
