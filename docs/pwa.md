# Logo, app icons and installing

The logo is a slate anvil with the branch mark above it, approved in issue #101. The two files in
[assets/logo/](../assets/logo/), `anvil-light.svg` and `anvil-dark.svg`, are the only drawings. Use them as they are.

![Both icons at 1024, 180, 60, 32 and 16 px on a light and a dark background](design/app-icon.png)

## Where the icon follows the system

| Place | Behaviour | Setting |
|---|---|---|
| iPhone and iPad | follows the phone's Home Screen icon style, or stays fixed | **Settings → App Icon**: Match iPhone (default), Light, Dark |
| Mac app and Dock, macOS 26 or newer | follows the system's icon appearance | none: macOS owns it |
| Mac app and Dock, macOS 14 to 25 | always light | none |
| Browser tab | follows the browser's light or dark setting | none |
| Installed web app | always light | none: a manifest and `apple-touch-icon` hold one icon |

A Mac app can only replace its Dock icon while it runs, so a fixed choice would be lost on quit. That is why the
setting is left out there. iOS remembers the choice itself, so the app does not save a second copy. iOS also shows its own
message each time the icon changes.

On the phone, that style is under Edit → Customize on the Home Screen. In its Default style every app's icon stays light,
even in dark mode, so Match iPhone does too. Its Dark style, or Auto in dark mode, gives the dark icon.

`AppIconLight` and `AppIconDark` name the same picture for both appearances. Without that, iOS darkens a light icon
by itself.

## Changing the logo

1. Replace the two SVG files in `assets/logo/`. Keep them square and full-bleed: each system cuts its own corners.
2. Run `scripts/icons.sh`. It needs a headless Chrome and rewrites every PNG, the two SVG copies in `dist/@/` and the
   picture above.
3. Run `node scripts/logo.mjs`. It fails when a copy differs from its source, an icon set is wrong or a replaced
   logo file is still in the repo. The `logo` gate runs it on every PR, including one that changes only pictures or docs.

`icon-maskable-512.png` draws the art at 75% so that Android's circle does not cut the horn or the base.
`scripts/macos-app-icon.sh` builds the Mac icon from the iPhone pictures when the app is packaged.

## Installing the web app

- **iPhone and iPad:** Safari → Share → Add to Home Screen. It opens full screen.
- **Mac:** Safari → File → Add to Dock, or Chrome's install button.
- **Android and desktop Chrome:** the install prompt. A long press on the icon offers **Repos** and **Activity**.

An installed app keeps the icon it was installed with. Remove it and add it again to get a new one.
There is no offline mode and no service worker: the data is live.

## Rules the checks enforce

- Every asset lives under `/@/`. `@` cannot appear in a repo name, so no file can hide a repo.
- The PNG sizes match the manifest, and the maskable icon is its own file.
- The iOS status bar style is `default`. `black-translucent` puts white text over light pages.
- The manifest's colours are the dark page colour, so the start screen does not flash white in dark mode.
