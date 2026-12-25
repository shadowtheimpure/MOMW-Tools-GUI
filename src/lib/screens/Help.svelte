<script lang="ts">
  // Help that works offline. Button names here must match the other screens.
  let { welcome }: { welcome: () => void } = $props();
  const windows = navigator.userAgent.includes("Windows");
  const mac = navigator.userAgent.includes("Mac");

  const topics = [
    { id: "start", label: "Getting started" },
    { id: "type", label: "Standard or Portable" },
    { id: "nexus", label: "Nexus accounts" },
    { id: "change", label: "Changing a list" },
    { id: "saves", label: "Saved games" },
    { id: "fix", label: "Fixing problems" },
  ];
  let topic = $state("start");
</script>

<section class="page">
  <header>
    <h1>Help</h1>
    <p class="muted">Choose a topic. This works without the internet.</p>
  </header>

  <div class="topics">
    {#each topics as t (t.id)}
      <button class:on={topic === t.id} aria-pressed={topic === t.id} onclick={() => (topic = t.id)}>{t.label}</button>
    {/each}
  </div>

  {#if topic === "start"}
    <div class="card">
      <h2>Getting started</h2>
      <p>
        You need your own copy of Morrowind. Follow the numbered steps in the menu, or click the Continue button at the
        top of the menu to go to the next one. A tick shows a step that is done. Grey steps can't be done yet.
      </p>
      <ol>
        <li>
          <strong>Tools Pack:</strong> click Open download page and save the file. Then select it and click Install Tools Pack.
          If you already have the pack unpacked, click Use your folder where it is… instead.
        </li>
        <li><strong>Nexus account:</strong> sign in. Most mods come from Nexus Mods.</li>
        <li><strong>Choose a mod list:</strong> pick a list, a type, a name and a place for it.</li>
        <li><strong>Locations:</strong> show the app where Morrowind and OpenMW are. OpenMW can be a folder, a zip file, its Windows installer, or its macOS .dmg file. The app takes OpenMW out of these without running anything. If OpenMW then doesn't start, run <code>vc_redist.x64.exe</code> in OpenMW's <code>redist</code> folder. Give each copy a name when you add it, so you can tell the official OpenMW from a fork; Rename changes it later. A copy the app unpacked can be deleted there with Delete…, once no mod list uses it. Your own OpenMW folders are only taken off the list.</li>
        <li><strong>Review and create:</strong> check your choices, then click Create. No mods are downloaded yet.</li>
        <li><strong>Install:</strong> click Get details to see the sizes, then Install or continue. A big list can take hours.</li>
        <li><strong>Configure:</strong> sets up OpenMW to use the mods.</li>
        <li><strong>Check and play:</strong> checks the files, then starts the game.</li>
      </ol>
      <p>
        <strong>With a Premium Nexus account</strong>, you can do steps 6 to 8 with one button: after Create, click Set
        up everything. It gets the list's details, installs the mods, configures them and checks the list by itself. With a Free account, do the
        steps one at a time.
      </p>
      <p>You can stop at any step. My mod lists shows what is left to do.</p>
      <button onclick={welcome}>What you need before you start</button>
    </div>
  {:else if topic === "type"}
    <div class="card">
      <h2>Standard or Portable</h2>
      <table>
        <thead><tr><th></th><th>Standard</th><th>Portable</th></tr></thead>
        <tbody>
          <tr><th>OpenMW and Morrowind</th><td>Uses the ones on this computer</td><td>Copies them into one folder</td></tr>
          <tr><th>Mods</th><td>In the list's folder</td><td>In the same folder</td></tr>
          <tr><th>Settings and saves</th><td>OpenMW's normal ones, shared by all Standard lists</td><td>Its own, in the same folder</td></tr>
          <tr><th>Can be moved</th><td>No</td><td>Yes</td></tr>
          <tr><th>Space needed</th><td>Less</td><td>More</td></tr>
        </tbody>
      </table>
      <ul>
        <li><strong>Pick Portable</strong> (recommended) to keep a list separate or take it with you.</li>
        <li><strong>Pick Standard</strong> to save space and use the OpenMW you already have.</li>
      </ul>
    </div>
    <div class="card">
      <h2>Moving a Portable folder</h2>
      <ol>
        <li>Close the game and this app.</li>
        <li>Move or copy the whole folder.</li>
        <li>Open the app. On My mod lists, click Find the folder… if you see it, or else Open a portable folder… at the bottom.</li>
      </ol>
      <p>
        To play without this app, {windows ? "open Play.cmd" : mac ? "double-click play.command" : "run play.sh"} in the
        folder. On another computer, sign in to Nexus again before you install mods.
      </p>
      <p>A folder only works on the kind of system it was made on: Windows, Linux or macOS.</p>
      {#if mac}
        <p>On a Mac, keep the folder on a Mac drive (APFS or Mac OS Extended). Drives such as exFAT can't hold the links OpenMW needs.</p>
      {:else if !windows}
        <p>If play.sh opens as text, right-click it and choose the option to run it as a program.</p>
      {/if}
    </div>
    <div class="card">
      <h2>Several Standard lists</h2>
      <p>They share OpenMW's settings, so only one is Active. To switch, run Configure for the list you want to play.</p>
    </div>
  {:else if topic === "nexus"}
    <div class="card">
      <h2>Free or Premium</h2>
      <ul>
        <li><strong>Premium:</strong> mods download by themselves, and you can set up a new list with one button.</li>
        <li>
          <strong>Free:</strong> Nexus pages open in your browser one at a time. Click Slow download on each. This works
          on Windows and Linux.
        </li>
      </ul>
      <p>With a Free account, this app opens Nexus download links during the install. Your own setting is put back when it ends.</p>
    </div>
    <div class="card">
      <h2>Signing in</h2>
      <ol>
        <li>Click Sign in with Nexus. Your browser opens.</li>
        <li>Approve “umo”. It is the tool that downloads the mods.</li>
        <li>Come back to this app.</li>
      </ol>
      <p>If that fails, open “That didn't work? Use a key instead”.</p>
      <p>
        The app never sees your password. Your Nexus key is kept in your computer's password storage, not in a list's
        folder.
      </p>
    </div>
  {:else if topic === "change"}
    <div class="card">
      <div class="msg warn flow"><strong>Any change can make your saved games unplayable.</strong> Copy them first. See Saved games.</div>
      <p>All of this is on My mod lists.</p>
      <table>
        <thead><tr><th>You want to</th><th>Click</th><th>Then run</th></tr></thead>
        <tbody>
          <tr><td>Turn mods off</td><td>Choose mods…</td><td>Configure</td></tr>
          <tr><td>Turn single plugins off or on</td><td>Choose mods…, then Plugins</td><td>Configure</td></tr>
          <tr><td>Turn mods back on</td><td>Choose mods…</td><td>Install, then Configure</td></tr>
          <tr><td>Add your own mods</td><td>My own mods…</td><td>Configure</td></tr>
          <tr><td>Update the list</td><td>Check for updates, then Update…</td><td>Get details, Install, then Configure</td></tr>
        </tbody>
      </table>
      <p>An update leaves your turned-off mods off and keeps your own mods. The app can't go back to the older mods.</p>
      <p>
        <strong>Remove…</strong> takes a list out of the app and keeps its files. <strong>Delete…</strong> deletes the
        list's files for good, after you tick a box and type the list's name. Your own Morrowind and OpenMW are never
        deleted. For a Standard list, OpenMW's settings and your saved games are kept too.
      </p>
    </div>
    <div class="card">
      <h2>Updating this app</h2>
      <p>
        The app tells you when a new version of itself is out. You can update, say "Not now" to be asked again next time,
        or say not to remind you about that version. You can also check in Settings, or turn the check off there.
      </p>
    </div>
    <div class="card">
      <h2>Your own mods</h2>
      <ul>
        <li>Add mod files… and Add folders… can take several at once. They open .zip, .7z, .rar and .tar.gz files.</li>
        <li>Choose where each mod loads. If two load in the same place, the lower one wins.</li>
        <li>
          To change the order, drag a mod by its handle (⠿), or use Top, Up, Down and Bottom. The handle also moves with the
          arrow keys, Home and End.
        </li>
        <li>With more than three mods, each shows one line. Click Show parts and where it loads to change it.</li>
        <li>To place a mod before or after one of the list's mods, type part of that mod's name in Find a mod.</li>
        <li>If a mod has several parts, tick the ones you want. Its readme may help.</li>
        <li>Click Save changes when you are done.</li>
      </ul>
    </div>
    <div class="card">
      <h2>Freeing space</h2>
      <p>
        Storage… deletes downloaded files. Later changes may have to download them again. Remove… only takes a list out
        of the app. It deletes no files.
      </p>
      <p>
        Shared downloads, on Settings, are experimental. They keep each download once for all your lists. Lists get links to them, which take
        no extra space, and don't download them again. Put the shared folder on the same drive as your lists. Deleting a
        list's downloads then frees nothing: delete unused ones on Settings instead.
      </p>
    </div>
  {:else if topic === "saves"}
    <div class="card">
      <h2>What can break them</h2>
      <p>Saved games depend on the mods they were made with. These can make them unplayable:</p>
      <ul>
        <li>Updating the list</li>
        <li>Turning mods on or off</li>
        <li>Adding, moving or removing your own mods</li>
      </ul>
      <p>It is safest to finish your game before you change a list.</p>
    </div>
    <div class="card">
      <h2>Staying on an older version of a list</h2>
      <p>
        You don't have to update a list. The app saves the list's load order and settings when you get its details, and
        Configure and Choose mods keep using them until you install a newer version.
      </p>
      <p>
        Lists from before app version 0.12.2 get this copy when you check for list updates or run Configure, if they are
        still up to date then. Older ones have to be updated once.
      </p>
    </div>
    <div class="card">
      <h2>Copies the app makes</h2>
      <p>
        Before an update or Configure, the app copies the list's saved games. The newest three copies are kept. To put one
        back, click Saved games… on My mod lists, then Put back… next to the copy. Saves with the same name are replaced,
        later saves are kept, and your saves as they are now are copied first.
      </p>
      <p>A copy may still need the mods it was made with.</p>
    </div>
    <div class="card">
      <h2>Copying them yourself</h2>
      <ol>
        <li>Close the game.</li>
        <li><strong>Portable:</strong> click Show folder on My mod lists, then open <span class="mono">userdata</span>.</li>
        <li>
          <strong>Standard:</strong> open OpenMW's normal user folder. On Windows it is usually
          <span class="mono">Documents\My Games\OpenMW</span>.
        </li>
        <li>Copy the <span class="mono">saves</span> folder to another place.</li>
      </ol>
      <p>If mods are already installed, Show my saves on the Install screen also opens the saves folder.</p>
      <p>To restore your saves, copy them back. They may still need the same mods as before.</p>
    </div>
  {:else}
    <p class="muted">Click the problem you have.</p>
    <details class="card">
      <summary>The tools refuse to run with administrator rights</summary>
      <p>Close the app and start it normally, not with “Run as administrator”.</p>
    </details>
    <details class="card">
      <summary>Some mods failed to install</summary>
      <p>Click Install again (retries failed mods). Nexus may be busy, so wait a while if it fails again.</p>
      <p>If one mod keeps failing, you can turn it off with Choose mods…. Other mods may need it.</p>
    </details>
    <details class="card">
      <summary>The install was stopped or the computer turned off</summary>
      <p>Open My mod lists and continue. On the Install screen, click Install or continue.</p>
    </details>
    <details class="card">
      <summary>I already started with the MOMW tools themselves</summary>
      <p>Create a new list here for the same mod list. On the Install screen, open Import an existing setup and choose the folder where umo put its mods, and umo's cache folder. The app copies the finished mods and downloads, so there must be room for the mods a second time.</p>
      <p>Then click Get details, and Install or continue for what is left. When the new list works, you can delete the old folders yourself.</p>
    </details>
    <details class="card">
      <summary>A setup wasn't finished</summary>
      <p>My mod lists shows it. Continue it there. Files that are complete are kept.</p>
    </details>
    <details class="card">
      <summary>Nothing happens after I click Slow download</summary>
      <p>Allow your browser to open the link with MOMW Tools GUI. Then click Open the page again on the Install screen and retry.</p>
    </details>
    <details class="card">
      <summary>Folders or files are missing</summary>
      <p>Run Install again, then Configure. If files are still missing, use Leave out missing files on the Configure screen.</p>
    </details>
    <details class="card">
      <summary>A mod keeps coming back, or a removed mod is still needed</summary>
      <p>
        Wraithguard's export writes a <span class="mono">momw-customizations.toml</span>, and Configure applies it every
        time. Mods it adds or removes come back, even after you change them in this app. Configure shows the file under
        Customizations, with anything in it that isn't there. Edit the file, or change the order in Wraithguard and export
        again, then run Configure. Mods you add with My own mods don't need to be in it.
      </p>
    </details>
    <details class="card">
      <summary>A mod file needs another one that is missing or loads too late</summary>
      <p>
        Find the mod with the needed plugin. Turn it on or add it, or move it earlier if it is your own mod. You can
        also turn off the mod that needs it, or just its plugin: in Choose mods…, click Plugins next to the mod. Use Choose
        mods… or My own mods…, then run Configure.
      </p>
    </details>
    <details class="card">
      <summary>Configure made things worse</summary>
      <p>On the Configure screen, find Earlier settings and click Go back to this.</p>
    </details>
    <details class="card">
      <summary>OpenMW is set up for another list</summary>
      <p>Standard lists share OpenMW's settings. Run Configure for the list you want to play.</p>
    </details>
    <details class="card">
      <summary>A Portable folder can't be found</summary>
      <p>If you moved it, click Find the folder… on My mod lists.</p>
    </details>
    <details class="card">
      <summary>The game doesn't start or closes by itself</summary>
      <ol>
        <li>On Check and play, click Check again.</li>
        <li>Click Run the full check. You can ignore anything marked harmless.</li>
        <li>Run Configure again.</li>
        <li>Look at the end of the game's log with Show the game's log.</li>
      </ol>
    </details>
  {/if}
</section>

<style>
  .page {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .topics {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .topics .on {
    border-color: var(--accent);
    color: var(--accent);
  }
  .flow {
    white-space: normal;
  }
  ol,
  ul {
    margin: 8px 0;
    padding-left: 22px;
  }
  li {
    margin: 6px 0;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    margin: 10px 0;
  }
  th,
  td {
    text-align: left;
    vertical-align: top;
    padding: 7px 10px 7px 0;
    border-bottom: 1px solid var(--line);
  }
  thead th {
    color: var(--muted);
  }
  summary {
    cursor: pointer;
  }
</style>
