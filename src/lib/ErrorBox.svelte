<script lang="ts">
  // An error, what to do about it, and details for a bug report.
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText } from "./api";

  let { text, kind = "err", lines = false }: { text: string; kind?: "err" | "warn"; lines?: boolean } = $props();

  const ISSUES = "https://github.com/shadowtheimpure/MOMW-Tools-GUI/issues/new";
  let copied = $state("");

  /** Advice for common problems, unless the message already says it. */
  function advice(t: string): string {
    const s = t.toLowerCase();
    const has = (...w: string[]) => w.some((x) => s.includes(x));
    if (has("enough free space", "free some space")) return "";
    if (has("no space", "disk full", "os error 112", "os error 28"))
      return "The drive is full. Free some space on it, then try again.";
    if (has("being used by another process", "os error 32"))
      return "Another program is using a file. Close the game, file windows and other programs, then try again.";
    if (has("access is denied", "permission denied", "os error 5)", "os error 13"))
      return "The app isn't allowed to change these files. Close other programs, and don't use a folder like Program Files. Then try again.";
    if (has("timed out", "timeout", "connection", "dns", "network", "error sending request", "couldn't reach", "offline"))
      return "Check that you're online, then try again. If a website is down, try again later.";
    if (has("401", "unauthorized", "api key is invalid", "invalid key"))
      return "Sign in to Nexus again on the Nexus account screen.";
    return "";
  }
  let hint = $derived(advice(text));

  async function copy() {
    copied = "";
    try {
      const details = await api.bugReport();
      await navigator.clipboard.writeText(`What happened: ${text}\n\n${details}`);
      copied = "Copied. Read it over, then paste it into a new issue on GitHub.";
    } catch (e) {
      copied = `Couldn't copy the details: ${errorText(e)}`;
    }
  }
</script>

<div class="msg {kind} box" class:lines>
  <div>{text}</div>
  {#if hint}<div class="hint"><strong>What to do:</strong> {hint}</div>{/if}
  <div class="more">
    <span class="muted">If this keeps happening:</span>
    <button class="link" onclick={copy}>Copy details for a bug report</button>
    <button class="link" onclick={() => openUrl(ISSUES).catch(() => {})}>Report a problem</button>
  </div>
  {#if copied}<div class="muted small">{copied}</div>{/if}
</div>

<style>
  .box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    white-space: normal;
  }
  .box.lines > div:first-child {
    white-space: pre-line;
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 14px;
    font-size: 12.5px;
  }
  .small {
    font-size: 12px;
  }
</style>
