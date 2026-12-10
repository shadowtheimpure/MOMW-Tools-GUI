# Customizing a mod list

You can turn a list's mods off and add mods of your own. This guide shows how.

The pictures use example mods. Red boxes show what to look at.

> **Any of these changes can make your saved games unplayable. [Copy your saves](#1-copy-your-saved-games) first.**

## Contents

- [The short version](#the-short-version)
- [Before you start](#before-you-start)
- [Run Configure](#run-configure)
- [Turn mods off](#turn-mods-off)
- [Turn off single plugins](#turn-off-single-plugins)
- [Turn mods back on](#turn-mods-back-on)
- [Add your own mods](#add-your-own-mods)
- [Choose where your mods load](#choose-where-your-mods-load)
- [Choose parts and plugins](#choose-parts-and-plugins)
- [Turn off or remove your own mods](#turn-off-or-remove-your-own-mods)
- [Check that it works](#check-that-it-works)
- [Undo a change](#undo-a-change)
- [When the list gets an update](#when-the-list-gets-an-update)
- [Fix problems](#fix-problems)
- [Words used here](#words-used-here)

## The short version

Every change starts on **My mod lists**. Your changes reach the game only after you run **Configure**.

| You want to | Click | Then run |
|---|---|---|
| Turn mods off | **Choose mods…** | Configure |
| Turn single plugins off or on | **Choose mods…**, then **Plugins** | Configure |
| Turn mods back on | **Choose mods…** | Install, then Configure |
| Add your own mods | **My own mods…** | Configure |
| Move your own mods in the load order | **My own mods…** | Configure |
| Turn your own mods off or on, or remove them | **My own mods…** | Configure |

If the list isn't fully installed yet, run Install before Configure. The app tells you what to run next.

![My mod lists, with Choose mods and My own mods marked](images/customize-mylists.png)

## Before you start

### 1. Copy your saved games

1. Close the game.
2. Find the `saves` folder:
   - **Portable list:** on My mod lists, click **Show folder**, then open `userdata`.
   - **Standard list:** open OpenMW's normal user folder. On Windows it is usually `Documents\My Games\OpenMW`.
3. Copy the `saves` folder to another place.

On the Install screen, **Show my saves** also opens this folder if the list is already installed.

A copy doesn't make a change safe. Old saves may still need the same mods they were made with. It is safest to finish your game before you change the list.

### 2. Make sure nothing is running

Close the game. Wait for any Install or Configure to finish.

### 3. Change a little at a time

Change one or two things, run Configure, and try the game. If something breaks, you know what caused it.

## Run Configure

Do this after every change.

1. Open **Configure** in the menu on the left.
2. Pick your list under **Mod list**.
3. **Standard list only:** tick **Change my normal OpenMW settings**.
4. Click **Configure**. If the list is already set up, the button says **Configure again**.

![The Configure screen, with the Configure button marked](images/customize-configure.png)

## Turn mods off

1. Open **My mod lists**.
2. On your list, click **Choose mods…**.
3. Untick the mods you don't want. You can use **Search** to find them. **About** opens a mod's page.
4. Read the warning. If asked, tick **I understand that my saved games may stop working**.
5. Click **Save**.
6. Run **Configure**. If the app says to run Install first, do that before Configure.

![Choose mods: one mod is unticked, and the box to tick and Save are marked](images/customize-choose.png)

**Good to know**

- Other mods may need the mod you turn off. Read its page first. If the app knows of a plugin that needs it, Choose mods shows it in red, with **Turn these plugins off**.
- Turning a mod off doesn't delete its files.
- If you turn off **Enlightened Flames**, Configure tells MOMW Configurator to leave the candle flames as they are. Otherwise Lumenaire would stop, looking for that mod's textures.
- If the list isn't installed yet, most mods that are off won't be downloaded. A few still are, because their names are too much like other mods' names. They won't load in the game.

## Turn off single plugins

Some mods hold many plugins, such as MOMW Patches with its patches for other mods. If you turn off a mod, its patch in such a mod still needs it, and Configure stops. Turn off just that patch instead. Some mods also offer choices as separate plugins.

1. On **My mod lists**, click **Choose mods…**.
2. Next to the mod, click **Plugins**. Or type the plugin's name in **Search**: only the matching plugins are shown.
3. Untick the plugins you don't want. Click **Save**.
4. Run **Configure**. The plugin's files stay installed, so turning it on again needs only Configure.

When you turn off a mod, Choose mods lists any installed plugin that needs it. Click **Turn these plugins off** to turn them all off.

## Turn mods back on

1. On **My mod lists**, click **Choose mods…**.
2. Tick the mods you want. To see only the ones that are off, tick **Only show mods that are off**. To turn on every mod, click **Turn all on**.
3. Read the warning, tick the box if asked, and click **Save**.
4. Run **Install**. Some mods may have to be downloaded again.
5. Run **Configure**.

## Add your own mods

Use this for mods that aren't on the list.

### What you can add

| You have | Click |
|---|---|
| `.zip`, `.7z`, `.rar` or `.tar.gz` files | **Add mod files…** |
| Folders that are already unpacked | **Add folders…** |

You can pick several files or several folders at once.

### Pick mods that fit

Read the mod's page before you add it. Look for three things:

- **Does it work with OpenMW?** Mods that need MWSE or MGE XE don't work in OpenMW.
- **Does it need other mods?** You need those too.
- **Does it clash with a mod on the list?** You may have to turn one of them off.

### Steps

1. Download the mod. You don't have to unpack it.
2. On **My mod lists**, click **My own mods…**.
3. Read the warning. If asked, tick **I understand that my saved games may stop working**.
4. Click **Add mod files…** or **Add folders…**, then pick your mods.
5. Choose [where each mod loads](#choose-where-your-mods-load), if its page says it matters.
6. If a mod has several parts, choose [the parts you want](#choose-parts-and-plugins).
7. If you changed anything in steps 5 or 6, click **Save changes**. To drop unsaved changes, click **Undo changes**.
8. Run **Configure**.

![My own mods, with the box to tick, Add mod files and Add folders marked](images/customize-add.png)

**Good to know**

- The app makes its own copy. Your files stay as they are.
- New mods are on at once and load after the whole list.
- The copy is kept with the list's mods. In a Portable list, it moves with the folder.
- If one mod can't be added, the app says why and still adds the others.
- The app can't run a mod's installer (FOMOD). It shows the mod's parts instead, and you pick from them.
- Your mods belong to one list only. Add them again for another list.

## Choose where your mods load

When two mods change the same thing, the one that loads **later** usually wins.

Each of your mods has a **Loads** setting:

| Setting | Use it when |
|---|---|
| **after the whole list** | You want your mod to win over the list's mods. This is the normal setting. |
| **before** a mod you pick | That mod should win over yours. |
| **after** a mod you pick | Your mod needs that mod, or should win over it, but doesn't have to be last. |

To pick the mod quickly, type part of its name in **Find a mod**. The list next to it then shows only the mods that match.

After you change this, click **Save changes** and run **Configure**.

**Two of your mods in the same place?** The lower one on the screen loads later, so it wins. To change the order:
- Drag a mod by its handle (⠿) to where you want it.
- Or use **Top**, **Up**, **Down** and **Bottom**.
- Or click the handle and use the arrow keys, **Home** and **End**.

With more than three mods, each one shows on a single line with where it loads. Click **Show parts and where it loads** to change it, or **Show all parts** to open them all.

![A mod set to load after Tamriel Rebuilt, with Loads, Up and Down marked](images/customize-place.png)

**Good to know**

- Patches made by the tools always load after your mods.
- If you pick a mod that doesn't load any files of that kind, the app uses the closest place that does. If it can't find one, your mod loads after the whole list.
- If your mod has a file with the same name as a file that loads earlier, the game uses yours.

## Choose parts and plugins

### Parts

Some mods hold several folders, such as `00 Core` and `01 Optional Patch`. Each folder is a part.

- If a mod has more than one part, tick the ones you want.
- At first, only the main part is ticked. If the app can't tell which is the main part, it ticks the first one.
- The mod's readme usually says what each part is for. Some parts can't be used together.

![A mod with three parts: two are ticked, and one plugin is used as grass](images/customize-parts.png)

### Plugins

Each plugin in a part that is on has a setting:

| Setting | What it does |
|---|---|
| **Use** | Loads the plugin. |
| **Use as grass** | Shows it as grass that you can walk through. Use it only for grass mods. |
| **Don't use** | Leaves the plugin out. The part's other files still load. |

`.omwscripts`, `.bsa` and `.ba2` files can't be used as grass.

After a change, click **Save changes** and run **Configure**.

## Turn off or remove your own mods

**To turn a mod off but keep it:** on **My own mods…**, untick its name, click **Save changes**, then run **Configure**. To use it again, tick it, save, and run Configure again.

**To remove a mod:**

1. On **My own mods…**, save or undo any other changes first.
2. Click **Remove…** next to the mod.
3. Click **Delete for good**. This deletes the app's copy and **can't be undone**. The file or folder you added it from is not deleted.
4. Run **Configure**.

![Removing a mod, with Delete for good marked](images/customize-remove.png)

## Check that it works

1. When Configure is done, read its **Check** box. It names missing files, and plugins that need something that isn't loaded.
2. On **Check and play**, click **Run the full check**. You can ignore anything marked harmless.
3. Start the game and look at what you changed.

The app can't spot every problem between mods, so try the game before you play for long.

![Check and play after a full check that found no problems](images/customize-play.png)

## Undo a change

| You want to undo | Do this |
|---|---|
| Mods you turned off | [Turn them back on](#turn-mods-back-on) |
| Mods you added | [Turn them off or remove them](#turn-off-or-remove-your-own-mods) |
| A Configure that went wrong | On the Configure screen, find **Earlier settings** and click **Go back to this** |

**Earlier settings** puts back only OpenMW's settings. It doesn't change your choices in Choose mods or My own mods. The next Configure uses those choices again.

![Earlier settings on the Configure screen, with Go back to this marked](images/customize-earlier.png)

To restore your saves, copy them back. They may need the same mods as before.

## When the list gets an update

- Mods you turned off stay off.
- Your own mods are kept.
- If the list no longer has a mod you turned off, Configure tells you. If the mod was renamed, turn it off again.
- If the list no longer has the mod that yours was placed next to, Configure tells you. Your mod then loads after the whole list.
- The app can't go back to the older mods.

After an update, run Configure, read its messages, and check your choices.

## Fix problems

**A button can't be clicked**
- Tick **I understand that my saved games may stop working**.
- Add and Remove don't work while you have unsaved changes. Click **Save changes** or **Undo changes**.
- Close the game, or wait for Install or Configure to finish.

**Play says to run Configure first**
- You changed the list. Run Configure.

**A mod keeps coming back, or a removed mod is still needed**
- Wraithguard's export writes a `momw-customizations.toml`, and MOMW Configurator applies it on every Configure. Mods it adds or removes come back, even after you change them in this app.
- The Configure screen shows the file under **Customizations**, with anything it adds that isn't there. Edit the file, or change the order in Wraithguard and export again. Then run Configure.
- Mods you add with **My own mods** are already placed by the app, so they don't need to be in that file.

**"Needs" a plugin**
- A plugin needs another one that isn't loaded. Turn on or add the mod that has it, or turn off the mod or [single plugin](#turn-off-single-plugins) that needs it.

**"Loads after it"**
- The needed plugin loads too late. If one of the mods is yours, change where it [loads](#choose-where-your-mods-load). If not, turn off the mod that needs it.

**"No files that OpenMW can use were found in it"**
- It may not be a mod for Morrowind, or its folders may be set up in an unusual way. Unpack it and add the right folder: the one with plugins, or with folders such as `meshes` and `textures`.

**The mod file is locked with a password**
- Unpack it yourself, then use **Add folders…**.

**The mod file is one part of several**
- Put all the parts in one folder, then add the first part.

**"7-Zip … is needed"**
- Add the Tools Pack on the first screen.

**"Some file names in it are too long"** (Windows)
- The list's folder path is too long for this mod. This can't be changed for a Standard list. A Portable folder can be moved to a shorter path, such as `C:\Games\My Modlist`.

**My mod loads but nothing changes in the game**
- Check that Configure ran after your last change.
- Check that the right part and plugin are on.
- Another mod may win over it. Load yours after that mod.
- Some changes don't show in an old save. Try a new game.

**My changes to OpenMW's settings files are gone**
- Configure writes these files again. Make your changes in the app where you can.

**The game doesn't start**
- Undo your last change and run Configure. If that doesn't help, click **Show the game's log** on Check and play, if it is there, and look at the end of the log.

## Words used here

| Word | Meaning |
|---|---|
| Plugin | A file that changes the game, such as `.esp`, `.esm`, `.omwaddon` or `.omwscripts` |
| Load order | The order in which the game reads mods |
| Part | One folder inside a mod that can be used on its own |
| Patch | A small file that helps mods work together |
| Configure | The step that sets up OpenMW to use your mods |
