# Rime

Rime is installed with the installer and ships with the **Frost** scheme. Its dictionaries are compiled when the package is built, so the first start does not wait for a deployment.

## Schemes

Open **Settings → Rime**.

- Schemes that are on in the **Schemes** list appear in the scheme menu (<kbd>F4</kbd> or <kbd>Ctrl</kbd> + <kbd>`</kbd> while typing). The first one is used when Rime starts.
- Only Frost full Pinyin is on by default. The other schemes that come with Frost (Shuangpin and so on) are installed; open **Schemes that are off** and turn them on.
- A change redeploys Rime by itself and takes effect a few seconds later.

## Get more schemes

**Get schemes** downloads Rime Ice, Wanxiang and other schemes in one click. The files go into your Rime user folder; the data shipped with the program is not touched.

## Grammar models

A grammar model makes whole sentences more accurate. Download one under **Grammar models** and choose **Use**: Frost, Rime Ice and Wanxiang switch to it and Rime redeploys. **Turn off** restores each scheme's own setting.

## Import from this computer

**Import from this computer** takes `.schema.yaml` / `.dict.yaml` files, a ZIP of a scheme repository, or a whole folder. This is how to bring an existing Rime setup along, for example from Weasel.

## User data and sync

- **User data → Open folder** opens your Rime user folder. Your own `*.custom.yaml` files go here.
- **Sync user data** merges your learned words with the sync folder and backs up your settings there. Point the sync folder at a cloud drive such as OneDrive and choose Sync once on each computer.

## Redeploy

Choose **Redeploy** after editing YAML files by hand. The right-click menu of the taskbar icon also has scheme switching, redeploy and sync.

### Scheme icons

A scheme can bring its own taskbar icon, written the way Weasel reads it, under the scheme's `schema:`:

```yaml
schema:
  schema_id: my_scheme
  name: My scheme
  icon: icons/zh.ico        # Chinese mode
  ascii_icon: icons/en.ico  # English mode, optional
```

Paths are relative to your Rime folder, then to the Rime data that ships with the program. Only `.ico` files of at most 1 MB are used. A scheme without icons shows 中 and 英. Redeploy and switch scheme once to see the change.

## Common situations

- **A change has no effect**: choose **Redeploy**, and check that the file is in the user folder and not in the program folder.
- **A scheme download fails**: downloads need to reach GitHub, and Settings must not run as administrator.
- **Typing is slow right after switching to a new scheme**: its dictionary is compiled once; after that it is fast.
