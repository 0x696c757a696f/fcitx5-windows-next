# Rime

Rime is installed with the installer and ships with the **Frost** scheme. Its dictionaries are compiled when the package is built, so the first start does not wait for a deployment.

## Schemes

Open **Settings → Rime**.

- Schemes that are on in the **Schemes** list appear in the scheme menu (<kbd>Ctrl</kbd> + <kbd>`</kbd> while typing). The first one is used when Rime starts.
- Only Frost full Pinyin is on by default. The other schemes that come with Frost (Shuangpin and so on) are installed; open **Schemes that are off** and turn them on.
- A change redeploys Rime by itself and takes effect a few seconds later.

## Switches

Schemes bring switches such as simplified or traditional characters, half or full width, and Chinese or Western punctuation. Change one in any of these ways:

| How | What it changes |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>3</kbd> | Chinese or Western punctuation |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>4</kbd> | Simplified or traditional characters |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>5</kbd> | Half or full width |
| Right-click menu of the taskbar icon | Every switch of the scheme |
| Scheme menu (<kbd>Ctrl</kbd> + <kbd>`</kbd>) | Every switch of the scheme |

Your choice is saved at once and kept after a restart, a redeployment or a change of scheme. The Chinese/English state is not kept. Hold the pointer over the taskbar icon to see the name of the current scheme; the state of its switches is in the right-click menu. When you turn a switch, a hint beside the caret names the new state, and half and full width also get a half moon and a full moon in front, which reads without knowing the language of the scheme. A shortcut does nothing special in a scheme that lacks that switch.

When the toggle key is <kbd>Shift</kbd>, a <kbd>Shift</kbd> tap in Rime uses the scheme's own English mode (`ascii_composer`): what happens to the typed code and how English mode looks follow the scheme's settings. When the scheme gives <kbd>Shift</kbd> nothing to do, the tap still switches to the English keyboard.

## Get more schemes

**Get schemes** downloads Rime Ice, Wanxiang and other schemes in one click. The files go into your Rime user folder; the data shipped with the program is not touched.

The Frost scheme that ships with the program has its dictionary compiled, without the source word lists. To write a dictionary that imports `cn_dicts` from Frost, download the ZIP from [its GitHub page](https://github.com/gaboolic/rime-frost) and bring it in with **Import from this computer** below.

## Grammar models

A grammar model makes whole sentences more accurate. Download one under **Grammar models** and choose **Use**: Frost, Rime Ice and Wanxiang switch to it and Rime redeploys. **Turn off** restores each scheme's own setting.

## Import from this computer

**Import from this computer** takes `.schema.yaml` / `.dict.yaml` files, a ZIP of a scheme repository, or a whole folder. This is how to bring an existing Rime setup along, for example from Weasel.

## User data and sync

- **User data → Open folder** opens your Rime user folder. Your own `*.custom.yaml` files go here.
- **Sync user data** merges your learned words with the sync folder and backs up your settings there. Point the sync folder at a cloud drive such as OneDrive and choose Sync once on each computer.

## Redeploy

Choose **Redeploy** after editing YAML files by hand. The right-click menu of the taskbar icon also has scheme switching, redeploy and sync; a hint near the pointer tells when they are running, done or failed. Deploying and syncing also send a system notification when they start and when they are done or have failed, including a deployment Rime starts by itself after a scheme changed; typing pauses meanwhile.

### Scheme icons

A scheme can bring its own taskbar icon, written the way Weasel reads it, under the scheme's `schema:`:

```yaml
schema:
  schema_id: my_scheme
  name: My scheme
  icon: icons/zh.ico        # Chinese mode
  ascii_icon: icons/en.ico  # English mode, optional
```

Paths are relative to your Rime folder, then to the Rime data that ships with the program. Only `.ico` files of at most 1 MB are used. A scheme without icons shows the first character of its name, and A in English mode. Redeploy and switch scheme once to see the change. When the scheme's <kbd>Shift</kbd> does nothing and the tap switches to the English keyboard, the icon shown is still the `ascii_icon` of the scheme you just used. When a scheme names an icon that is in neither folder, the Rime page in Settings says which file is missing.

## Common situations

- **A change has no effect**: choose **Redeploy**, and check that the file is in the user folder and not in the program folder.
- **A scheme download fails**: downloads need to reach GitHub, and Settings must not run as administrator.
- **Typing is slow right after switching to a new scheme**: its dictionary is compiled once; after that it is fast.
