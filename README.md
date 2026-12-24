# Gordia

Android tweak app without root, with a Material You UI.

Latest official release: [v0.3.0](https://github.com/isac12345/gordia/releases/tag/v0.3.0).

## Status

- Official release 0.3.0.
- Known issues: pairing through notification and automatic address discovery were not tested on an emulator; connection only lasts while the app is alive; on P65 Lock high refresh leaves `min_refresh_rate` at `60.0`; Fixed performance state cannot be read back on P65; Tweaks page content overlaps the status bar while scrolling.
- After a reboot, Wireless debugging is turned off and must be enabled again.

## Next update

- Test pairing notification and automatic address discovery on a real phone.
- Measure avatar smoothness at 30 fps on P65.
- Fix Tweaks page overlap with the status bar while scrolling.
- Investigate Lock high refresh `min_refresh_rate` on P65.
- Add a way to verify Fixed performance state.

## Install

- Android 11 or newer.
- The signing key is the same as the previous ui-m3 build, so it should install over it. If rejected, run "Restore original settings", uninstall, then install.
- Run "Restore original settings" before uninstalling so saved original values are not lost.

## Build

Built with GitHub Actions (APK workflow).
