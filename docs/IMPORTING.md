# Importing an existing setup

If you started installing a mod list with the MOMW tools themselves (umo), the app can copy what is finished into a new list, so you don't start over. It doesn't matter how far you got. Your original folders aren't changed.

The pictures use an example list. Red boxes show what to look at.

> **This is new and has only been tried with a small made-up mod list.** Keep your old setup until the new list works.

## Contents

- [Before you start](#before-you-start)
- [1. Do the first five steps in the app](#1-do-the-first-five-steps-in-the-app)
- [2. Choose your umo folders](#2-choose-your-umo-folders)
- [3. See what can be imported](#3-see-what-can-be-imported)
- [4. Import](#4-import)
- [5. Install what is left](#5-install-what-is-left)
- [What is imported](#what-is-imported)
- [Fix problems](#fix-problems)

## Before you start

- Install this app, if you haven't: see [Installing](../README.md#installing).
- Close umo. The app can't read its records while it runs.
- Make sure there is enough free space. The finished mods are copied, so they take their space a second time until you delete the old setup. Downloads usually take no extra space if the new list is on the same drive.
- Know where your two umo folders are:
  - **The mods folder** you gave umo when you set it up. It has a folder inside with the mod list's name, such as `total-overhaul`.
  - **umo's cache folder**, with its records (`cache.db`) and downloads (`archive-cache`). If it is in the usual place, the app fills it in:

    | System | Usual place |
    |---|---|
    | Windows | `%LOCALAPPDATA%\umomwd\umomwd\Cache` |
    | Linux | `~/.cache/umomwd` |
    | macOS | `~/Library/Caches/umomwd` |

## 1. Do the first five steps in the app

You import on the **Install** screen, which is step 6 in the menu. It opens once these five steps are done:

| Step in the menu | What to do |
|---|---|
| 1. **Tools Pack** | Add the MOMW Tools Pack. You can use the one you already have: click **Use your folder where it is…** and select its folder. The app doesn't change it. |
| 2. **Nexus account** | Sign in to Nexus Mods. Do this even if umo was already signed in, because the app doesn't use umo's key. |
| 3. **Choose a mod list** | Choose the **same mod list** as your old setup. Then choose Standard or Portable, and a new folder for it. Don't choose your old umo folder. |
| 4. **Locations** | Choose your Morrowind and your OpenMW. You can use the ones from your old setup. |
| 5. **Review and create** | Check your choices and click **Create**. No mods are downloaded yet. |

Steps 1, 2 and 4 are already done if you have used the app before. You still need to create a new list, because you can only import into a list that has no mods.

**You are ready to import when** the new list is chosen on the **Install** screen and **Import an existing setup** is shown below it. Don't click **Get details**, **Install or continue** or **Set up everything** yet: import first.

## 2. Choose your umo folders

1. Open the **Install** screen and choose the new list.
2. Open **Import an existing setup**.
3. Next to **Mods folder**, click **Choose…** and select your umo mods folder.
4. Check **umo's cache folder**. If it is empty or isn't the right one, click **Choose…** and select it.
5. Click **See what can be imported**.

![The Install screen with Import an existing setup open, and both Choose buttons and See what can be imported marked](images/import-choose.png)

## 3. See what can be imported

Nothing is copied yet. The app shows:

- **Finished mods:** these are copied, and not installed again unless the mod list changed them since.
- **Mods to install again:** these weren't finished. Install does them later.
- **Downloads:** these don't have to be downloaded again, if they are still the right version.
- **Space needed,** and how much is free on the new list's drive.

If this looks right, click **Import**.

![The numbers of finished mods, mods to install again, downloads and the space needed, with Import marked](images/import-found.png)

## 4. Import

Copying can take a while with a large list. You can click **Stop**. To continue later, import from the same folders again: what was already copied is kept. If you click Install instead, the unfinished copy is removed.

![Copying your setup, with a progress bar and Stop marked](images/import-running.png)

## 5. Install what is left

1. When the import is done, click **Get details**.
2. Click **Install or continue**. Only what is missing or has changed is installed.
3. Go on with **Configure** and **Check and play** as usual.

With a Premium Nexus account, you can click **Set up everything** instead. It does all of this by itself.

![The message after the import, with Get details and Install or continue marked](images/import-done.png)

When the new list works, you can delete the old folders yourself.

## What is imported

| | Imported |
|---|---|
| Finished mods, with umo's records of them | Yes |
| Finished downloads | Yes |
| Mods that weren't finished | No, Install does them again |
| OpenMW settings | No, Configure makes them |
| Saved games | No |
| `momw-customizations.toml` | No |
| Your Nexus key | No, sign in on the Nexus account screen |

## Fix problems

**"umo is running"**: wait for it to finish, or stop it with Ctrl+C in its window. Then try again.

**No umo records were found.** Check that you chose the right cache folder: it has a `cache.db` file in it. Without umo's records, the mods can't be kept, because umo would delete them and unpack them again. The downloads can still be imported.

**"has no folder named …"**: the new list is for another mod list than your old setup, or you chose the wrong mods folder. Choose the folder that has the mod list's own folder in it.

**Install can't be opened in the menu.** Point at it to see which step is missing. See [the first five steps](#1-do-the-first-five-steps-in-the-app).

**"Import an existing setup" isn't shown.** The chosen list already has all its mods. Choose the new list at the top of the Install screen, or create one.

**"This mod list already has mods"**: create a new list and import into that one.

**There isn't enough free space.** Free some space, or create the new list on another drive. On another drive, only the downloads that are still needed are copied.

**More mods are installed again than expected.** umo saves its records when it ends normally or is stopped with Ctrl+C. If it crashed or was closed another way, some finished mods aren't in its records. Mods that changed on the website since then are also installed again.
