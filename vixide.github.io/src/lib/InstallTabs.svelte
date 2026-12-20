<script lang="ts">
  // The hero's install command, one tab per route (macOS and Linux,
  // Windows, npm, Cargo), each a CopyCommand. Plain buttons with the
  // WAI-ARIA tabs pattern: arrow keys move between tabs, Home and End jump.
  import CopyCommand from '#lib/CopyCommand.svelte';

  const release = 'https://github.com/vixide/vix/releases/latest/download';

  const tabs = [
    { id: 'brew', name: 'macOS & Linux', command: 'brew install vixide/tap/vix', label: 'Copy the Homebrew install command' },
    {
      id: 'windows',
      name: 'Windows',
      command: `powershell -ExecutionPolicy Bypass -c "irm ${release}/vix-tui-installer.ps1 | iex"`,
      label: 'Copy the PowerShell install command'
    },
    { id: 'npm', name: 'npm', command: 'npm install -g @vixide/vix', label: 'Copy the npm install command' },
    { id: 'cargo', name: 'Cargo', command: 'cargo install vix-tui', label: 'Copy the cargo install command' }
  ];

  let selected = $state(0);
  let buttons: HTMLButtonElement[] = $state([]);

  function onkeydown(event: KeyboardEvent): void {
    const last = tabs.length - 1;
    let next = selected;
    if (event.key === 'ArrowRight') next = selected === last ? 0 : selected + 1;
    else if (event.key === 'ArrowLeft') next = selected === 0 ? last : selected - 1;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = last;
    else return;
    event.preventDefault();
    selected = next;
    buttons[next]?.focus();
  }
</script>

<div class="install-tabs">
  <div class="install-tablist" role="tablist" aria-label="Install Vix with" tabindex="-1" {onkeydown}>
    {#each tabs as tab, i (tab.id)}
      <button
        bind:this={buttons[i]}
        type="button"
        role="tab"
        id={`install-tab-${tab.id}`}
        aria-selected={selected === i}
        aria-controls={`install-panel-${tab.id}`}
        tabindex={selected === i ? 0 : -1}
        onclick={() => (selected = i)}
      >
        {tab.name}
      </button>
    {/each}
  </div>
  {#each tabs as tab, i (tab.id)}
    <div
      role="tabpanel"
      id={`install-panel-${tab.id}`}
      aria-labelledby={`install-tab-${tab.id}`}
      hidden={selected !== i}
    >
      <CopyCommand command={tab.command} label={tab.label} />
    </div>
  {/each}
</div>
