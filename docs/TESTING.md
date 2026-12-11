# Testing

What has been tested, how, and what hasn't. See the [README](../README.md) for what the app does.

The latest check was version 0.10.7, which shadowtheimpure ran on Windows and Linux.

## Windows

shadowtheimpure has tested everything here in the real app on Windows, unless a note says otherwise.

### Setting up

- Add the MOMW Tools Pack from a downloaded file. The app checks the file first, and then checks that the tools start.
- Sign in to Nexus Mods on its website, with a Premium or a Free account. The key is kept in Windows' password storage, never in a mod list's folder.
- Choose a mod list, then review your choices before anything is created.
- Use OpenMW from a folder or a zip file.
- Use OpenMW from its Windows installer, without running it (tested with the 0.51.0 installer).
- Continue a setup that was stopped partway.

### Two kinds of mod list

- **Standard** uses the OpenMW and Morrowind you already have.
  - Have several Standard lists. The app shows which one is active, and Configure switches between them.
- **Portable** keeps OpenMW, Morrowind, the tools, mods, settings and saves in one folder.
  - Move the folder to another drive, or copy it to another Windows PC.
  - Start the game without this app, using `Play.cmd`.

### Installing mods

- See the download and install sizes first.
- Install a whole list with a Premium account.
- Set up a new list with one button, with a Premium account: details, install, configure and check.
- Install with a Free account, clicking "Slow download" on each Nexus page (tested with a few files, not a whole list).
- See how many mods are downloaded out of the total.
- See the speed of each file, and the total speed, in MB/s.
- Stop and continue, or close the app during a download and continue later.

### Configuring and playing

- Set up OpenMW for the list with MOMW Configurator.
- Go back to your earlier settings.
- Leave missing files out of the load order (tested only by Claude, on a real list).
- Prepare walking paths for characters (tested only by Claude, on a real Portable list).
- Check the list before playing, and run a full check with OpenMW-Validator.
- Start the game from the app.

### Changing a list

- Turn mods off and on again.
- Add your own mods, several at once, from `.zip`, `.7z` and `.rar` files.
- Choose where your own mods load, and remove them again.
- Check for list updates.

### Managing lists and the app

- See all your lists in one place, each with its next step.
- Remove a list from the app without deleting its files.
- Delete a Standard or a Portable list and its files, after the two confirmations.
- Delete downloaded files to free space.
- Copies of saved games, made before an update or Configure, and putting one back.
- Name a copy of OpenMW when it's added from a download, and rename copies later.
- Delete a copy of OpenMW the app unpacked.
- Choose a default folder for new lists, and check for updates when the app opens.
- Read the built-in help without the internet.

## Linux

shadowtheimpure tested these in the real app on Ubuntu 24.04, running inside Windows (WSL), with a Standard list and a Premium account:

- Add the Linux Tools Pack and the official OpenMW file.
- Sign in to Nexus, and stay signed in after closing the app.
- Install the whole Starter Pack, with download speeds shown, and stop and continue partway.
- Configure the list and run the full check.
- Start a new game, save it, and load it again.

And on Linux Mint 22 in VirtualBox, with the AppImage, a Standard list and a Premium account, unless a note says otherwise:

- Sign in to Nexus, and stay signed in after closing the app or restarting (Mint asks for the keyring password).
- Install a list, with stop and continue partway.
- Configure the list and run the full check.
- Start the game.
- Turn mods off and on again.
- Add your own mods and remove them.
- Prepare walking paths for characters.
- Install with a Free account, clicking "Slow download" on each Nexus page, with stop and continue (tested with a few files, not a whole list).

And on Kubuntu 24.04 (KDE) in VirtualBox, with the AppImage and a Premium account, unless a note says otherwise:

- Sign in to Nexus, and stay signed in after closing the app or restarting.
- Install mods, with stop and continue partway.
- Configure the list and prepare walking paths for characters.
- Start the game.
- Install with a Free account, clicking "Slow download" on each Nexus page, with stop and continue (tested with a few files, not a whole list).

And on Fedora 45 (KDE) in VirtualBox, with the AppImage:

- Add the Tools Pack.
- Sign in to Nexus, and stay signed in after closing the app or restarting.
- Install mods, with stop and continue partway.
- Configure the list and start the game.
- With a Portable list: create it from the OpenMW download, install a small list with stop and continue, configure it and prepare walking paths, play and save. Then move the folder, start the game with `play.sh`, load the save, find the folder again in the app, and configure again.

Dolphin, the file manager, showed a general icon for the AppImage there. The app itself showed its own icon.

Tested only by Claude:

- Portable lists, on Ubuntu 24.04 (WSL): create one from a download and from a folder, configure the Starter Pack, move the folder, and start the game to its main menu. The graphics driver's cache and a small umo icon are the only files found outside it.
- The (fake) Nexus key is saved in GNOME Keyring, also when no wallet exists yet. The app starts KWallet itself and uses it directly. Versions 5 and 6 were tested with a pretend KWallet. KeePassXC and other keyrings that support Secret Service should work, but haven't been tested.
- Nexus links for Free accounts: your own link setting is put back afterwards.

shadowtheimpure also tested on Linux:

- The one-button setup for a new list, with a Premium account.
- Deleting a Standard and a Portable list and their files.

## Confirmed by users

A user confirmed that these changes from 0.10.10 work in the real app:

- Turn off single plugins of a list's mod, and turn off the plugins that need a mod that is off.
- See when Configure also applies a `momw-customizations.toml`, such as Wraithguard writes, and what in it isn't there.
- Configure doesn't stop on an old merged plugin when Wraithguard's customizations are in use.
- My own mods says when a mod's plugins are only in parts that aren't ticked.

A user confirmed that dragging your own mods into order, new in 0.10.12, works in the real app.

## Updating this app

shadowtheimpure tested these in the real app on Windows and Linux:

- Update from 0.10.2 to 0.10.3, and from 0.10.3 to 0.10.4.
- Choose not to be reminded about a version again.

Tested only by Claude:

- Find the newest version on GitHub and download it, on Windows and Linux (real releases, into a test folder).
- Replace the app only if the download is right, and leave it alone if it is damaged, changed or stopped.
- Replace a program that is running, on Windows.
- The update window's other choices, with pretend data.

## Not tested yet

- New in 0.10.7, tested only by Claude with automated tests and pretend data: finding the OpenMW download, the free space check before installing, and error advice with bug-report details (no error could be caused on purpose to try it).
- New in 0.10.9, tested only by Claude with automated tests on Windows and Linux: using a Tools Pack folder you already have, where it is.
- New in 0.10.11, tested only by Claude with automated tests and MOMW Configurator and Lumenaire runs in WSL on test data: when a tool fails, Configure names it and shows its own error, and a Lumenaire lock left by a stopped run is removed.
- New in 0.10.11, tested only by Claude with automated tests and runs in WSL on test data with a fake key: umo (sync and install), MOMW Configurator and GoCoverify run with `--verbose`; up to 400 lines of umo's messages are kept, the bug report holds the last 200 lines, and the account parts of download links are hidden in it. umo `install --verbose` itself was not run.
- New in 0.10.12, tested only by Claude in the Linux test copy with pretend mods: in My own mods, Top and Bottom, folding each mod to one line, and (fixed after 0.10.12) moving a mod with the arrow keys, Home and End. Finding a list mod by name was not tried on screen, because the test copy has no list mods.
- New in 0.10.12, tested only by Claude with automated tests and MOMW Configurator runs in WSL on test data: with Enlightened Flames turned off, Configure passes `--skip-enlightened-flames`, so Lumenaire doesn't stop on the missing flame textures.
- New after 0.11.0, tested only by Claude with automated tests on Windows and Linux (also with a list on another drive): shared downloads. Each download is kept once in a shared folder, and lists get hard links to it before Install. That umo accepts such a file without downloading it again, or opening a Nexus page, was read in umo 0.11.4's source code, not tried with a real install. In the Linux test copy with two pretend lists, Share existing downloads now added both files, replaced the second list's copy with a link, and Storage showed it as shared. Taking files from the shared folder during Install, and deleting unused ones, were not tried on screen.
- A real update of a list to a newer version, because lists rarely change. Claude has tested pretend updates on Windows: from start to end, stopped partway, with mods turned off, and with your own mods added.
- Installing a whole list with a Free account (not planned, because it takes too long)
- `.rar` mods split into several files
- Portable lists on Linux: other distros, moving to another computer, and drives such as exFAT
- Linux distros and desktops not listed above
- Everything on macOS. The newer macOS features have only automated tests, which ran on GitHub's Macs: Portable folders (OpenMW copied as a whole app), Nexus links, and the app updating itself.
