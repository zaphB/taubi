<script lang="ts">
  let { children } = $props();
  import { onMount } from 'svelte';

  let theme = $state<"dark" | "light" | "hacky">("dark");

  function toggleTheme() {
    if (theme === "dark") theme = "light";
    else if (theme === "light") theme = "hacky";
    else theme = "dark";
  }

  onMount(() => {
    const saved = localStorage.getItem('taubi-theme') as any;
    if (saved === "dark" || saved === "light" || saved === "hacky") {
      theme = saved;
    }
  });

  $effect(() => {
    localStorage.setItem('taubi-theme', theme);
    document.documentElement.setAttribute('data-theme', theme);
  });
</script>

<div class="app-wrapper" data-theme={theme}>
  <button class="theme-toggle" onclick={toggleTheme} title="Change Theme">
    {#if theme === "dark"}
      🌙 Dark
    {:else if theme === "light"}
      ☀️ Light
    {:else}
      📟 Hacky
    {/if}
  </button>
  
  {@render children()}
</div>

<style>
  .app-wrapper {
    min-height: 100vh;
    transition: background-color 0.3s, color 0.3s;
  }

  .theme-toggle {
    position: fixed;
    top: 1rem;
    right: 1rem;
    z-index: 1000;
    padding: 0.5rem 1rem;
    border-radius: 0;
    cursor: pointer;
    font-weight: bold;
    font-size: 0.8rem;
    border: 2px solid transparent;
    transition: all 0.2s;
    box-shadow: 0 2px 5px rgba(0,0,0,0.2);
  }

  /* Theme Variables */
  :global([data-theme="dark"]) {
    --bg-color: #000;
    --text-color: #e4e6eb;
    --accent-color: #0084ff;
    --border-color: #444;
    --item-bg: #000;
    --item-hover: #111;
    --meta-color: #b0b3b8;
    --font-main: 'Inter', system-ui, sans-serif;
  }

  :global([data-theme="light"]) {
    --bg-color: #fff;
    --text-color: #1c1e21;
    --accent-color: #0084ff;
    --border-color: #000;
    --item-bg: #fff;
    --item-hover: #fafafa;
    --meta-color: #65676b;
    --font-main: 'Inter', system-ui, sans-serif;
  }

  :global([data-theme="hacky"]) {
    --bg-color: #000;
    --text-color: #0f0;
    --accent-color: #006400;
    --border-color: #0f0;
    --item-bg: #001a00;
    --item-hover: #003300;
    --meta-color: #0a0;
    --font-main: 'Courier New', Courier, monospace;
  }

  :global(body) {
    margin: 0;
    padding: 0;
    background-color: var(--bg-color);
    color: var(--text-color);
    font-family: var(--font-main);
    transition: background-color 0.3s, color 0.3s;
  }

  /* Theme-specific toggle styles */
  :global([data-theme="dark"]) .theme-toggle {
    background: #3a3b3c;
    color: white;
    border-color: #555;
  }
  :global([data-theme="light"]) .theme-toggle {
    background: white;
    color: black;
    border-color: #ccc;
  }
  :global([data-theme="hacky"]) .theme-toggle {
    background: #000;
    color: #0f0;
    border: 1px solid #0f0;
    font-family: 'Courier New', Courier, monospace;
    box-shadow: 0 0 5px #0f0;
  }
</style>