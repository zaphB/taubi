<script lang="ts">
  /**
   * Chat List Page
   * This page handles the listing, sorting, and connection of chats.
   * It integrates with the Tauri backend to manage a manifest of connected chats.
   */
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { flip } from "svelte/animate";

  type ChatMeta = {
    id: string;
    name: string;
    last_modified: number;
    exists: boolean;
    path: string;
  };

  // --- State ---
  let chats = $state<ChatMeta[]>([]);
  let manualOrder = $state<string[]>([]);
  let sortMode = $state<"alpha" | "newest" | "manual">("alpha");
  let status = $state("");
  let confirmingChat = $state<{id: string, name: string} | null>(null);
  let missingChat = $state<{id: string, name: string, path: string} | null>(null);


  function handleChatClick(chat: ChatMeta) {
    if (!chat.exists) {
      missingChat = { id: chat.id, name: chat.name, path: chat.path };
    } else {
      window.location.href = `/chat/${chat.id}`;
    }
  }


  async function recreateMissingChat() {
    if (!missingChat) return;
    try {
      await invoke("add_connected_chat", { name: missingChat.name, path: missingChat.path });
      missingChat = null;
      await loadChats();
    } catch (e) {
      status = "Error recreating chat: " + e;
    }
  }

  async function removeMissingChat() {
    if (!missingChat) return;
    try {
      await invoke("remove_connected_chat", { id: missingChat.id });
      missingChat = null;
      await loadChats();
    } catch (e) {
      status = "Error removing chat: " + e;
    }
  }
  async function loadChats() {
    try {
      const meta = await invoke<ChatMeta[]>("list_connected_chats");
      chats = meta;
    } catch (e) {
      status = "Error loading chats: " + e;
    }
  }

  async function loadOrder() {
    try {
      manualOrder = await invoke<string[]>("load_manual_order");
    } catch (e) {
      console.error("Error loading order:", e);
    }
  }

  async function loadSortMode() {
    try {
      sortMode = (await invoke<string>("load_sort_mode")) as "alpha" | "newest" | "manual";
    } catch (e) {
      console.error("Error loading sort mode:", e);
    }
  }

  async function saveOrder() {
    try {
      await invoke("save_manual_order", { order: manualOrder });
    } catch (e) {
      status = "Error saving order: " + e;
    }
  }

  // Merges the fixed manual order with any newly added chats that aren't in the list yet
  function normalizedOrder(): string[] {
    const ids = sortedChats.map((c) => c.id);
    const order = manualOrder.filter((id) => ids.includes(id));
    for (const id of ids) {
      if (!order.includes(id)) order.push(id);
    }
    return order;
  }

  function moveUp(index: number) {
    if (sortMode !== "manual") return;
    if (index === 0) return;

    const order = normalizedOrder();
    const id = sortedChats[index].id;
    const pos = order.indexOf(id);

    if (pos > 0) {
      [order[pos - 1], order[pos]] = [order[pos], order[pos - 1]];
      manualOrder = order;
      saveOrder();
    }
  }

  function moveDown(index: number) {
    if (sortMode !== "manual") return;
    if (index === sortedChats.length - 1) return;

    const order = normalizedOrder();
    const id = sortedChats[index].id;
    const pos = order.indexOf(id);

    if (pos !== -1 && pos < order.length - 1) {
      [order[pos], order[pos + 1]] = [order[pos + 1], order[pos]];
      manualOrder = order;
      saveOrder();
    }
  }

  async function createNewChat() {
    try {
      const folder = await open({ directory: true, multiple: false });
      if (!folder) return;
      
      const chatName = prompt("Choose Chat name:");
      if (!chatName) return;
      
      await invoke("add_connected_chat", { name: chatName, path: folder });
      
      status = "New chat created!";
      await loadChats();
    } catch (e) {
      status = "Error creating chat: " + e;
    }
  }

  async function connectExistingChat() {
    try {
      const file = await open({ 
        directory: false, 
        multiple: false, 
        filter: [{ name: 'Text Files', extensions: ['txt'] }] 
      });
      if (!file) return;
      
      const fileName = file.split(/[\\\/]/).pop()?.replace('.txt', '') || "Unknown Chat";
      await invoke("add_connected_chat", { name: fileName, path: file });

      status = "Chat connected!";
      await loadChats();
    } catch (e) {
      status = "Error connecting chat: " + e;
    }
  }

  async function handleTauriDrop(payload: { paths: string[] }) {
    if (window.location.pathname !== '/') return;
    const path = payload.paths[0];
    if (!path) return;

    try {
      let name = "";
      if (path.endsWith('.txt')) {
        name = path.split(/[\\\/]/).pop()?.replace('.txt', '') || "Unknown Chat";
      } else {
        name = prompt("Folder detected. Choose Chat name:") || "Unknown Chat";
      }
      
      await invoke("add_connected_chat", { name, path });
      status = `Connected: ${name}`;
      await loadChats();
    } catch (e) {
      status = "Error adding dropped item: " + e;
    }
  }

  function disconnectChat(e: Event, id: string, name: string) {
    if (e) {
      e.preventDefault();
      e.stopPropagation();
    }
    confirmingChat = { id, name };
  }

  async function confirmDisconnect() {
    if (!confirmingChat) return;
    const { id } = confirmingChat;
    try {
      await invoke("remove_connected_chat", { id });
      status = "Chat disconnected.";
      await loadChats();
    } catch (err) {
      status = "Error disconnecting chat: " + err;
    } finally {
      confirmingChat = null;
    }
  }

  function cancelDisconnect() {
    confirmingChat = null;
  }

  let sortedChats = $derived.by(() => {
    let list = [...chats];
    if (sortMode === "alpha") {
      list.sort((a, b) => a.name.localeCompare(b.name));
    } else if (sortMode === "newest") {
      list.sort((a, b) => b.last_modified - a.last_modified);
    } else if (sortMode === "manual") {
      list.sort((a, b) => {
        const idxA = manualOrder.indexOf(a.id);
        const idxB = manualOrder.indexOf(b.id);
        const posA = idxA === -1 ? Infinity : idxA;
        const posB = idxB === -1 ? Infinity : idxB;
        return posA - posB;
      });
    }
    return list;
  });

  let draggingIndex = $state<number | null>(null);

  function handleDragPointerDown(e: Event, index: number) {
    if (sortMode !== "manual") return;
    e.preventDefault();
    draggingIndex = index;
    document.body.style.cursor = "grabbing";
    window.addEventListener("pointermove", handleDragPointerMove);
    window.addEventListener("pointerup", handleDragPointerUp, { once: true });
  }

  // Updates the manual order list in real-time as the user drags a chat row
  function handleDragPointerMove(e: PointerEvent) {
    if (draggingIndex === null) return;

    const row = (e.target as Element | null)?.closest?.("[data-chat-index]");
    if (!row) return;
    const target = Number(row.getAttribute("data-chat-index"));
    if (Number.isNaN(target) || target === draggingIndex) return;

    const ids = sortedChats.map((c) => c.id);
    const [moved] = ids.splice(draggingIndex, 1);
    ids.splice(target, 0, moved);
    manualOrder = ids;
    draggingIndex = target;
    saveOrder();
  }

  function handleDragPointerUp() {
    draggingIndex = null;
    document.body.style.cursor = "";
    window.removeEventListener("pointermove", handleDragPointerMove);
  }

  async function updateSortMode(mode: "alpha" | "newest" | "manual") {
    sortMode = mode;
    try {
      await invoke("save_sort_mode", { mode });
    } catch (e) {
      console.error("Failed to save sort mode:", e);
    }
  }

  onMount(() => {
    let unlistenList: (() => void) | undefined;
    let unlistenDrop: (() => void) | undefined;
    let unlistenManifest: (() => void) | undefined;

    async function init() {
      await loadOrder();
      await loadSortMode();
      await loadChats();
      
      try {
        unlistenList = await listen("chats-list-changed", () => {
          loadChats();
        });
        
        unlistenManifest = await listen("manifest-changed", () => {
          loadChats();
        });

        unlistenDrop = await listen("tauri://drag-drop", (event: any) => {
          handleTauriDrop(event.payload);
        });
      } catch (e) {
        console.error("Failed to initialize listeners", e);
      }
    }

    init();

    return () => {
      if (unlistenList) unlistenList();
      if (unlistenDrop) unlistenDrop();
      if (unlistenManifest) unlistenManifest();
    };
  });
</script>

<main class="container">
  <h1 class="title">Taubi Chat</h1>
  <p class="subtitle">Connect your chats from anywhere on your disk</p>

  <div class="controls">
    <div class="connect-group">
      <button class="connect-btn" onclick={createNewChat}>Create new chat</button>
      <button class="connect-btn" onclick={connectExistingChat}>Connect existing chat</button>
    </div>

    <div class="sort-controls">
      <span class="sort-label">Sort by:</span>
      <div class="sort-toggle-group">
        <button class={sortMode === 'alpha' ? 'sort-toggle-btn active' : 'sort-toggle-btn'} onclick={() => updateSortMode('alpha')}>Alphabetical</button>
        <button class={sortMode === 'newest' ? 'sort-toggle-btn active' : 'sort-toggle-btn'} onclick={() => updateSortMode('newest')}>Newest</button>
        <button class={sortMode === 'manual' ? 'sort-toggle-btn active' : 'sort-toggle-btn'} onclick={() => updateSortMode('manual')}>Manual</button>
      </div>
    </div>
  </div>

  <div class="chat-list">
    {#if sortedChats.length === 0}
      <div class="empty-state">
        No chats connected. Create a new chat or connect an existing one!
      </div>
    {:else}
      {#each sortedChats as chat, index (chat.id)}
        <div class={draggingIndex === index ? 'chat-row dragging' : 'chat-row'}
             animate:flip={{ duration: 250 }}
             data-chat-index={index}>
          
          {#if sortMode === "manual"}
            <div class="drag-handle" 
                 role="button"
                 tabindex="0"
                 onkeydown={(e) => e.key === 'Enter' && handleDragPointerDown(e, index)}
                 onpointerdown={(e) => handleDragPointerDown(e, index)}>
              <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/></svg>
            </div>
            <div class="sort-btns">
              <button class="sort-btn" onclick={() => moveUp(index)} disabled={index === 0}>↑</button>
              <button class="sort-btn" onclick={() => moveDown(index)} disabled={index === sortedChats.length - 1}>↓</button>
            </div>
          {/if}

          <div 
            onclick={() => handleChatClick(chat)} 
            class={"chat-item" + (chat.exists ? "" : " missing")} 
          >
            <div class="chat-icon">
              {chat.name.charAt(0).toUpperCase()}
            </div>
            <div class="chat-info">
              <span class="chat-name">{chat.name}</span>
              <span class="chat-meta">Last activity: {new Date(chat.last_modified * 1000).toLocaleString()}</span>
            </div>
            <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="arrow"><path d="M5 12h14"/><path d="m12 5 7 7-7 7"/></svg>
          </div>
          <button class="disconnect-btn" aria-label="Disconnect chat" onclick={(e) => disconnectChat(e, chat.id, chat.name)}>
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-2 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>
          </button>
        </div>
      {/each}
    {/if}
    </div>
  
  <p class="status">{status}</p>
</main>

{#if confirmingChat}
  <div class="confirm-overlay">
    <div class="confirm-modal">
      <h3>Disconnect Chat</h3>
      <p>Are you sure you want to disconnect <strong>{confirmingChat.name}</strong>?<br>
      <small>(Files and media will not be deleted from disk)</small></p>
      <div class="confirm-btns">
        <button class="cancel-btn" onclick={cancelDisconnect}>Cancel</button>
        <button class="confirm-btn" onclick={confirmDisconnect}>Disconnect</button>
      </div>
    </div>
  </div>
{/if}

{#if missingChat}
  <div class="confirm-overlay">
    <div class="confirm-modal">
      <h3>Chat File Missing</h3>
      <p>The file for <strong>{missingChat.name}</strong> could not be found on disk.<br>
      Would you like to recreate it or remove it from the list?</p>
      <div class="confirm-btns">
        <button class="cancel-btn" onclick={() => missingChat = null}>Cancel</button>
        <button class="confirm-btn" style="background: var(--accent-color);" onclick={async () => {
          await invoke("add_connected_chat", { name: missingChat.name, path: missingChat.path });
          missingChat = null;
          await loadChats();
        }}>Recreate</button>
        <button class="confirm-btn" onclick={async () => {
          await invoke("remove_connected_chat", { id: missingChat.id });
          missingChat = null;
          await loadChats();
        }}>Remove</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .container {
    max-width: 100%;
    margin: 0 auto;
    padding: 3rem 2rem;
    display: flex;
    flex-direction: column;
    height: 90vh;
  }

  .title {
    text-align: center;
    margin-bottom: 0.5rem;
    font-size: 2rem;
  }

  .subtitle {
    text-align: center;
    color: var(--meta-color);
    margin-bottom: 2rem;
    font-size: 1rem;
  }

  .controls {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    margin-bottom: 2rem;
  }

  .connect-group {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .connect-btn {
    flex-grow: 1;
    padding: 1rem;
    background: var(--accent-color);
    color: white;
    border: none;
    border-radius: 0;
    font-weight: bold;
    font-size: 1.1rem;
    cursor: pointer;
    transition: opacity 0.2s;
  }

  .connect-btn:hover {
    opacity: 0.9;
  }

  .sort-controls {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 1rem;
    font-size: 0.9rem;
    color: var(--meta-color);
  }

  .sort-label {
    font-weight: bold;
    color: var(--text-color);
  }

  .sort-toggle-group {
    display: flex;
    border: 1px solid var(--border-color);
    background: var(--item-bg);
  }

  .sort-toggle-btn {
    padding: 0.4rem 0.8rem;
    background: none;
    border: none;
    border-right: 1px solid var(--border-color);
    color: var(--meta-color);
    cursor: pointer;
    font-size: 0.85rem;
    transition: all 0.2s;
  }

  .sort-toggle-btn:last-child {
    border-right: none;
  }

  .sort-toggle-btn.active {
    background: var(--accent-color);
    color: white;
  }

  .sort-toggle-btn:hover:not(.active) {
    background: var(--item-hover);
    color: var(--text-color);
  }

  .chat-list {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    overflow-y: auto;
  }

  .chat-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .drag-handle {
    cursor: grab;
    padding: 0.5rem;
    color: var(--meta-color);
    display: flex;
    align-items: center;
    justify-content: center;
    touch-action: none;
  }
  .drag-handle:active {
    cursor: grabbing;
  }

  .chat-row.dragging .chat-item {
    opacity: 0.55;
    border-color: var(--accent-color);
    border-style: dashed;
  }

  .chat-item.missing {
    border-color: #dc3545;
    background: rgba(220, 53, 69, 0.05);
  }
  .chat-item.missing:hover {
    background: rgba(220, 53, 69, 0.1);
  }

  .sort-btns {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sort-btn {
    background: none;
    border: none;
    color: var(--meta-color);
    cursor: pointer;
    padding: 2px 5px;
    font-size: 0.8rem;
    border-radius: 0;
  }
  .sort-btn:hover:not(:disabled) {
    background: var(--item-hover);
    color: var(--text-color);
  }
  .sort-btn:disabled {
    opacity: 0.3;
    cursor: default;
  }

  .chat-item {
    flex-grow: 1;
    display: flex;
    align-items: center;
    padding: 1rem;
    background: var(--item-bg);
    border: 1px solid var(--border-color);
    border-radius: 0;
    text-decoration: none;
    color: var(--text-color);
    transition: transform 0.1s, background 0.2s;
    cursor: pointer;
  }

  .chat-item:hover {
    background: var(--item-hover);
    transform: translateX(5px);
  }

  .disconnect-btn {
    background: none;
    border: none;
    color: var(--meta-color);
    cursor: pointer;
    padding: 0.5rem;
    border-radius: 0;
    transition: color 0.2s, background 0.2s;
  }

  .disconnect-btn:hover {
    color: #dc3545;
    background: rgba(220, 53, 69, 0.1);
  }

  .chat-icon {
    width: 40px;
    height: 40px;
    background: var(--border-color);
    border-radius: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    font-weight: bold;
    margin-right: 1rem;
    color: var(--meta-color);
  }

  .chat-info {
    flex-grow: 1;
    display: flex;
    flex-direction: column;
  }

  .chat-name {
    font-weight: bold;
    font-size: 1.1rem;
  }

  .chat-meta {
    font-size: 0.8rem;
    color: var(--meta-color);
  }

  .arrow {
    color: var(--meta-color);
  }

  .empty-state {
    text-align: center;
    color: var(--meta-color);
    margin-top: 3rem;
    font-style: italic;
  }

  .status {
    font-size: 0.8rem;
    color: var(--meta-color);
    text-align: center;
    margin-top: 1rem;
  }

  .confirm-overlay {
    position: fixed;
    top: 0;
    left: 0;
    width: 100vw;
    height: 100vh;
    background: rgba(0,0,0,0.5);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 2000;
    backdrop-filter: blur(2px);
  }

  .confirm-modal {
    background: var(--item-bg);
    color: var(--text-color);
    padding: 2rem;
    border-radius: 0;
    border: 1px solid var(--border-color);
    max-width: 400px;
    text-align: center;
    box-shadow: 0 10px 25px rgba(0,0,0,0.2);
  }

  .confirm-modal h3 {
    margin-top: 0;
    margin-bottom: 1rem;
    font-size: 1.2rem;
  }

  .confirm-modal p {
    margin-bottom: 2rem;
    line-height: 1.5;
  }

  .confirm-btns {
    display: flex;
    gap: 1rem;
    justify-content: center;
  }

  .cancel-btn {
    background: var(--border-color);
    color: var(--text-color);
    padding: 0.6rem 1.5rem;
  }

  .confirm-btn {
    background: #dc3545;
    color: white;
    padding: 0.6rem 1.5rem;
    font-weight: bold;
  }
</style>