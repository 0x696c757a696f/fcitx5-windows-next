# Troubleshooting

## Install and start

**The installer shows "unknown publisher".**
Pre-releases have no Authenticode signature yet. Choose **More info → Run anyway**. Every file carries both an Ed25519 and an ML-DSA-65 signature; the steps are under "How to verify" on the release page.

**The antivirus program reports a file.**
Pre-releases have no Authenticode signature, and some antivirus programs flag that together with what an input method has to do: start other programs and register itself. Check the file first, following "How to verify" on the release page. If it matches, you can send it to the vendor for correction, for example [Kaspersky](https://opentip.kaspersky.com/) or [Microsoft](https://www.microsoft.com/wdsi/filesubmission).

**Fcitx5 is missing from <kbd>Win</kbd> + <kbd>Space</kbd>.**
Run the installer again (portable build: run `Start Fcitx5.exe` again and approve the administrator prompt). If it is still missing, check under Windows **Settings → Time & language → Language & region** that Chinese is added, and add Fcitx5 to the keyboards of that language.

**Fcitx5 is selected but no Chinese comes out.**
Tap <kbd>Shift</kbd> in case it is in English mode. Then run `fcitx5-control --status` to see whether the engine is running, or `fcitx5-control --restart-engine`.

**The taskbar says automatic restarts are paused.**
After the input engine fails to start several times in a row, the launcher stops retrying quickly to save power and tries again every 30 minutes. The usual cause is a configuration that enables only an input method that cannot be loaded. Open Settings, add Pinyin on the **Input Methods** page and make it the default.

## Games

**Keys conflict with the input method in a game.**
List the game's executable under **Settings → General → Apps without the input method**, one per line. After the game is restarted, its keys go straight to the game.

**The game's anti-cheat refuses the input method.**
Some anti-cheat systems reject modules without an Authenticode signature. The game then gets plain keyboard input and is otherwise unaffected. This project does not hide from or work around anti-cheat. See [Games and anti-cheat](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/docs/anti-cheat-compatibility.md).

**No candidate window in a fullscreen game.**
Another process draws the candidate window and cannot draw over exclusive fullscreen. Switch the game to borderless windowed mode.

## Sandboxie

**No Chinese in a program that runs in a sandbox.**
By default the sandbox keeps the program away from the input engine, which runs outside. Make a separate sandbox for programs you trust, open its settings in Sandboxie-Plus, choose **Edit ini Section** and add:

```ini
OpenPipePath=\Device\NamedPipe\Fcitx5WindowsNext.stable.v2.*
UnrestrictedToken=y
```

Then close the programs in that sandbox and start them again. The first line opens only the connection to Fcitx5. The second keeps your Windows identity in the sandbox, because the engine only accepts the signed-in user; files and the registry stay redirected, but the sandbox protects less. Do not use it for programs you do not trust.

Tested with Chrome in Sandboxie Classic. Choose candidates with the keyboard; choosing them with the mouse has not been tested in a sandbox.

## Plugins and Rime

**The plugin list does not refresh, or a download fails.**
The plugin page needs to reach GitHub. Also, do not start Settings with "Run as administrator": the downloader refuses to run elevated.

**A plugin is installed but its input method is not listed.**
Choose **Add** under **Settings → Input Methods**; new input methods are listed there.

**A Rime change has no effect.**
Choose **Redeploy** under **Settings → Rime**. Your own files belong in the user folder (**User data → Open folder**).

## Appearance

**The candidate text is too small or too large.**
**Settings → Appearance → Font size**. The candidate window scales with each monitor's display scale by itself.

**My own theme is missing or "could not be loaded".**
Run `fcitx5-control --themes-check <file>`; it names what is wrong. The usual causes are too little contrast or an id that differs from the folder name. See [Themes](Themes.md).

## Updates

**How do I turn automatic updates off?**
**Settings → General → Updates**, turn off **Update automatically**.

**How do I update the portable build?**
Download the new zip, extract it and copy the `data` folder over from the old one.

## Still stuck

Open an [issue](https://github.com/0x696c757a696f/fcitx5-windows-next/issues) with the output of `fcitx5-control --status`, your Windows version and the app where it happens. Please do not paste what you typed. Report security problems privately as described in [SECURITY.md](https://github.com/0x696c757a696f/fcitx5-windows-next/blob/main/SECURITY.md).
