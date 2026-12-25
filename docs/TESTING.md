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

A user confirmed that all features up to 0.11.2 work in the real app, including these, which before had been tested only by Claude:

- Finding the OpenMW download, the free space check before installing, and error advice with bug-report details (0.10.7).
- Using a Tools Pack folder you already have, where it is (0.10.9).
- When a tool fails, Configure names it and shows its own error, and a Lumenaire lock left by a stopped run is removed (0.10.11).
- umo, MOMW Configurator and GoCoverify run with `--verbose`; umo's messages are kept for the bug report, with the account parts of download links hidden (0.10.11).
- In My own mods: Top and Bottom, folding each mod to one line, moving a mod with the arrow keys, Home and End, and finding a list mod by name (0.10.12).
- With Enlightened Flames turned off, Configure passes `--skip-enlightened-flames` (0.10.12).
- Shared downloads (experimental, 0.11.1): sharing existing downloads, taking files from the shared folder during Install, and deleting unused ones.
- The Install screen shows its steps at once, and "Count finished downloads" only once a list has started downloading (0.11.2).

A user confirmed on a live Bazzite system, an immutable Linux distro, that 0.11.5 fixes this error while configuring: "openmw-iniimporter: error while loading shared libraries: libboost_program_options.so.1.83.0". Linux copies of OpenMW that have the programs but not the start scripts now find the libraries in their own `lib` folder. Claude got the same error in WSL with OpenMW 0.51.0 and its start scripts taken out; with the change, the INI importer and the navmesh tool ran to the end.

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

- New after 0.11.2, tested only by Claude with automated tests and in a CachyOS VM (live session, KDE Plasma 6, network blocked, a fake key in a password-protected KWallet that was locked): the password storage is asked for the Nexus key once per run, not by each screen, so only one KWallet password window shows; the app waits for it at most 90 seconds. While it waits, the screens say to enter the storage's password; after that they say it didn't answer, that its window may be behind the app, and offer Try again, which worked after the password was entered. 0.11.2 on the same VM stayed on "Checking…" while the window was open (it was behind the app), and asked again on each screen. With no key saved, KWallet is asked whether there is one without opening the wallet, so no window shows; this direct KWallet path wasn't used in the VM, where KDE's ksecretd offers the Secret Service.
- New in 0.11.4, tested only by Claude with automated tests and in the same CachyOS VM, both with a test build and with the published 0.11.4 AppImage: all screens share one 90-second wait, counted from when the app first asks the password storage, so opening a screen no longer starts the wait again. The Nexus account screen showed the "didn't answer" message 90 seconds after the app started, although it was opened later; Install and the Nexus account screen then showed it at once, with still only one KWallet window. After the wallet password was entered, the next screen showed the account signed in without Try again. A refused (cancelled) KWallet window is reported, and asked again only on Try again. In 0.11.3 each screen started its own 90-second wait, so a screen that was left before then never showed the message.

- New in 0.12.2, tested only by Claude: Configure stays with the version of a list that is installed. The app saves the list's load order and settings with its details, and gives them to MOMW Configurator instead of the site's newest ones. The real Configurator (Tools Pack 1.60) and its tools ran to the end with a saved copy, on Windows (Portable) and in WSL without internet (Portable and Standard). The test list had the older S3maphore folder from before list version 9.4.3: with the site's settings Configure failed like in a user's report ("S3maphore.esp: file does not exist"), and with matching saved settings it worked. That copy was today's list changed back by hand, not a real older one. Not tried: the whole way in the app, from Get details through Install to a real new version on the site; Choose mods and My own mods with an older version; and Tools Pack 1.62.
- New in 0.12.1, tested only by Claude in WSL: a SteamOS user got "MOMW Configurator couldn't be started: Permission denied (os error 13)". Claude got the same error in two ways: with tools that had lost their permission to run, and on a drive that doesn't let programs start. The app now gives the permission back in folders it made, and explains the drive problem. With 0.12.1, that user's report from SteamOS shows MOMW Configurator, Delta Plugin and GoCoverify all starting. Which of the two causes they had, and whether the app or the user fixed it, isn't known.
- New in 0.12.0, tested only by Claude: importing a setup made with the MOMW tools themselves. Automated tests on Windows and Linux cover both kinds of list, stopping and continuing, missing or damaged records, and a running umo. With the real umo 0.11.4 on Linux (WSL, no internet, a made-up list of three mods), an imported list kept its two finished mods and fetched only the third, whether the list's details were fetched before or after the import. Not tried: a real mod list, the real umo on Windows after an import, and records from other umo versions. An import from another drive was tried on Linux with small made-up files: only the download that was still needed was copied.
- A real update of a list to a newer version, because lists rarely change. Claude has tested pretend updates on Windows: from start to end, stopped partway, with mods turned off, and with your own mods added.
- Installing a whole list with a Free account (not planned, because it takes too long)
- `.rar` mods split into several files
- Portable lists on Linux: other distros, moving to another computer, and drives such as exFAT
- Linux distros and desktops not listed above
- Everything on macOS. The newer macOS features have only automated tests, which ran on GitHub's Macs: Portable folders (OpenMW copied as a whole app), Nexus links, and the app updating itself.
