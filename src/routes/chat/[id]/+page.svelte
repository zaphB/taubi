<script lang="ts">
  /**
   * Chat View Page
   * This page displays a specific chat's messages and allows sending new messages
   * and mirroring files to the local filesystem.
   */
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { openUrl, revealItemInDir, openPath } from "@tauri-apps/plugin-opener";
  import { onMount, tick } from "svelte";
  import { page } from '$app/stores';
  import { marked } from 'marked';
  import DOMPurify from 'dompurify';
  import katex from 'katex';
  import 'katex/dist/katex.min.css';
  import * as pdfjs from 'pdfjs-dist';
  import pdfjsWorker from 'pdfjs-dist/build/pdf.worker.mjs?url';

  // Set up PDF.js worker
  pdfjs.GlobalWorkerOptions.workerSrc = pdfjsWorker;

  type Message = {
    sender: string;
    timestamp: string;
    text?: string;
    filePath?: string;
    type: 'text' | 'image';
    base64?: string;
    loadError?: boolean;
    isFile?: boolean;
    fileSize?: number;
  };

  /**
   * Generates a Base64 image preview of the first page of a PDF.
   */
  async function generatePdfPreview(base64: string): Promise<string | null> {
    try {
      const binaryString = atob(base64);
      const bytes = new Uint8Array(binaryString.length);
      for (let i = 0; i < binaryString.length; i++) {
        bytes[i] = binaryString.charCodeAt(i);
      }

      const loadingTask = pdfjs.getDocument({ data: bytes });
      const pdf = await loadingTask.promise;
      const page = await pdf.getPage(1);
      
      const viewport = page.getViewport({ scale: 5 }); // Higher res for preview
      const canvas = document.createElement('canvas');
      const context = canvas.getContext('2d');
      if (!context) return null;

      canvas.height = viewport.height;
      canvas.width = viewport.width;

      await page.render({ canvasContext: context, viewport, canvas }).promise;
      return canvas.toDataURL('image/jpeg', 0.7);
    } catch (e) {
      console.error("PDF preview generation failed:", e);
      return null;
    }
  }

  const IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'ico', 'svg', 'avif'];

  function fileExt(path?: string): string {
    return path?.split('.').pop()?.toLowerCase() ?? '';
  }

  function isDisplayableImage(path?: string): boolean {
    return IMAGE_EXTENSIONS.includes(fileExt(path));
  }

  function fileNameFromPath(path?: string): string {
    return path?.split(/[\\\/]/).pop() || '';
  }

  function formatBytes(n?: number): string {
    if (n === undefined) return "";
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  // --- State ---
  let chatId = $derived($page.params.id);
  let messageText = $state("");
  let sender = $state("User");
  let allMessages = $state<Message[]>([]);
  let visibleCount = $state(50);
  let visibleMessages = $derived(allMessages.slice(-visibleCount));
  let outOfOrderFlags = $derived.by(() => {
    const flags = new Array(allMessages.length).fill(false);
    let maxTs = 0;
    for (let i = 0; i < allMessages.length; i++) {
      const ts = new Date(allMessages[i].timestamp).getTime();
      if (ts < maxTs) {
        flags[i] = true;
      }
      if (ts > maxTs) {
        maxTs = ts;
      }
    }
    return flags;
  });
  let status = $state("");
  let debugMode = $state(false);
  let chatBoxEl = $state<HTMLElement | null>(null);
  let isAtBottomState = $state(false);
  let isLoading = false;
  let lastLoadEndTime = 0;
  let lastLoadDuration = 0;

  // Textarea resize state
  let textareaHeight = $state(40); // Initial height in px
  let isResizing = $state(false);

  function startResize(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    isResizing = true;
    const startY = e.clientY;
    const startH = textareaHeight;

    const onMouseMove = (moveEvent: MouseEvent) => {
      if (!isResizing) return;
      const deltaY = startY - moveEvent.clientY;
      textareaHeight = Math.max(40, Math.min(1600, startH + deltaY));
    };

    const onMouseUp = () => {
      isResizing = false;
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  }

  $effect(() => {
    const count = allMessages.length;
    if (chatBoxEl && count > 0) {
      tick().then(() => {
        chatBoxEl?.scrollTo({ top: chatBoxEl.scrollHeight });
      });
    }
  });

  $effect(() => {
    if (status) {
      const timer = setTimeout(() => {
        status = "";
      }, 3000);
      return () => clearTimeout(timer);
    }
  });

  $effect(() => {
    const interval = setInterval(() => {
      if (isAtBottomState && visibleCount > 100) {
        console.log(`Culling DOM: reducing visibleCount from ${visibleCount} to 100`);
        visibleCount = 100;
      }
    }, 10000);
    return () => clearInterval(interval);
  });

  async function loadSender() {
    try {
      sender = await invoke<string>("load_sender");
    } catch (e) {
      console.error("Failed to load sender:", e);
    }
  }

  function saveSender() {
    invoke("save_sender", { sender }).catch((e) =>
      console.error("Failed to save sender:", e)
    );
  }

  function renderKatex(tex: string, displayMode: boolean): string {
    try {
      return katex.renderToString(tex.trim(), { displayMode, throwOnError: false });
    } catch {
      return displayMode ? `$$${tex}$$` : `$${tex}$`;
    }
  }

  function parseMarkdown(text: string | undefined) {
    if (!text) return "";
    try {
      const mathStore: string[] = [];
      const stash = (html: string) => {
        mathStore.push(html);
        return `MATHPLACEHOLDER${mathStore.length - 1}`;
      };

      let processed = text;
      processed = processed.replace(/\\$\\$([\\s\\S]+?)\\$\\$/g, (_m, tex) => stash(renderKatex(tex, true)));
      processed = processed.replace(/\\$([^$\\n]+?)\\$/g, (_m, tex) => stash(renderKatex(tex, false)));

      const html = marked.parse(processed, { breaks: true });
      if (typeof html !== 'string') {
        console.warn("marked.parse returned non-string:", html);
        return text;
      }

      // Chat files are mirrored from other hosts and must never execute
      // markup: strip everything DOMPurify considers unsafe (scripts,
      // event handlers, javascript: URLs, ...) before injecting via @html.
      const safe = DOMPurify.sanitize(html.replace(/MATHPLACEHOLDER(\d+)/g, (_m, i) => mathStore[Number(i)] ?? ''));
      return safe;
    } catch (e) {
      console.error("Markdown parse error:", e);
      return text || "";
    }
  }

  // Image Viewer State
  let fullscreenIndex = $state<number | null>(null);
  let fullscreenImg = $derived(fullscreenIndex !== null ? allMessages[fullscreenIndex] : null);
  let zoom = $state(1);
  let panX = $state(0);
  let panY = $state(0);
  let lastMouseX = $state(0);
  let lastMouseY = $state(0);
  let contextMenu = $state<{ x: number, y: number, path: string } | null>(null);

  // Handles zooming in the image viewer, centering the zoom on the mouse cursor
  function applyZoom(delta: number, mouseX: number, mouseY: number) {
    const oldZoom = zoom;
    zoom = Math.max(1, Math.min(15, zoom + delta));
    
    if (zoom === 1) {
      panX = 0;
      panY = 0;
    } else if (oldZoom !== zoom) {
      const relX = (mouseX - panX) / oldZoom;
      const relY = (mouseY - panY) / oldZoom;
      panX += relX * (oldZoom - zoom);
      panY += relY * (oldZoom - zoom);
    }
  }

  function getImageMessages() {
    return allMessages.filter(m => m.type === 'image' && m.base64);
  }

  // Scrolls to a specific message, loading more history if necessary
  async function scrollToMessage(index: number) {
    if (!chatBoxEl) return;
    const target = chatBoxEl;
    const viewportHeight = target.clientHeight;

    while (true) {
      const element = target.querySelector(`[data-msg-idx="${index}"]`) as HTMLElement;
      if (element) {
        const targetScroll = element.offsetTop - (viewportHeight / 2);
        customSmoothScroll(target, Math.max(0, targetScroll), 600);
        break;
      }

      if (index < allMessages.length - visibleCount) {
        const batchSize = Math.floor(50 + 1.5 * visibleCount);
        visibleCount = Math.min(allMessages.length, visibleCount + batchSize);
        await tick();
      } else {
        break;
      }
    }
  }

  async function nextImage() {
    const imgs = getImageMessages();
    if (fullscreenIndex === null || imgs.length === 0) return;
    const currentIdx = imgs.findIndex(m => m === allMessages[fullscreenIndex]);
    const nextIdx = (currentIdx + 1) % imgs.length;
    fullscreenIndex = allMessages.indexOf(imgs[nextIdx]);
    resetZoom();
    await scrollToMessage(fullscreenIndex);
  }

  async function prevImage() {
    const imgs = getImageMessages();
    if (fullscreenIndex === null || imgs.length === 0) return;
    const currentIdx = imgs.findIndex(m => m === allMessages[fullscreenIndex]);
    const prevIdx = (currentIdx - 1 + imgs.length) % imgs.length;
    fullscreenIndex = allMessages.indexOf(imgs[prevIdx]);
    resetZoom();
    await scrollToMessage(fullscreenIndex);
  }

  function resetZoom() {
    zoom = 1;
    panX = 0;
    panY = 0;
  }

  async function refreshChat() {
    if (!chatId) return;
    try {
      const loaded = await invoke<Message[]>("load_chat", { chatId });
      const updatedMessages = [...loaded];
      
      for (let i = 0; i < updatedMessages.length; i++) {
        const msg = updatedMessages[i];
        if (msg.type === 'image' && msg.filePath) {
          const ext = fileExt(msg.filePath);
          if (isDisplayableImage(msg.filePath)) {
            try {
              const b64 = await invoke<string>("get_image_base64", { path: msg.filePath });
              updatedMessages[i] = { ...msg, base64: b64, loadError: false, isFile: false };
            } catch (e) {
              console.error("Failed to load image base64", e);
              updatedMessages[i] = { ...msg, base64: undefined, loadError: true };
            }
          } else if (ext === 'pdf') {
            try {
              const previewPath = msg.filePath + ".preview.jpg";
              try {
                const cachedB64 = await invoke<string>("get_image_base64", { path: previewPath });
                const size = await invoke<number>("get_file_size", { path: msg.filePath });
                updatedMessages[i] = { 
                  ...msg, 
                  base64: cachedB64, 
                  loadError: false, 
                  isFile: false, 
                  fileSize: size
                };
                continue;
              } catch (e) {
                console.log("No cached preview found, generating...");
              }

              const b64 = await invoke<string>("get_file_base64", { path: msg.filePath });
              const preview = await generatePdfPreview(b64);
              const size = await invoke<number>("get_file_size", { path: msg.filePath });
              
              if (preview) {
                const b64Data = preview.split(',')[1];
                const binaryString = atob(b64Data);
                const bytes = new Uint8Array(binaryString.length);
                for (let i = 0; i < binaryString.length; i++) {
                  bytes[i] = binaryString.charCodeAt(i);
                }
                try {
                  await invoke("save_media_file", { 
                    chatId, 
                    filename: fileNameFromPath(msg.filePath) + ".preview.jpg", 
                    data: Array.from(bytes) 
                  });
                } catch (e) {
                  console.error("Failed to cache PDF preview", e);
                }
              }

              updatedMessages[i] = { 
                ...msg, 
                base64: preview || undefined, 
                loadError: !preview, 
                isFile: !preview, 
                fileSize: size
              };
            } catch (e) {
              console.error(`Failed to process PDF ${msg.filePath}:`, e);
              updatedMessages[i] = { ...msg, isFile: true, loadError: true };
            }
          } else {
            try {
              const size = await invoke<number>("get_file_size", { path: msg.filePath });
              updatedMessages[i] = { ...msg, isFile: true, fileSize: size, loadError: false };
            } catch (e) {
              console.error("Failed to get file size", e);
              updatedMessages[i] = { ...msg, isFile: true, fileSize: undefined, loadError: true };
            }
          }
        }
      }
      allMessages = updatedMessages;
    } catch (e) {
      status = "Error loading chat: " + e;
    }
  }

  async function setupWatcher() {
    if (!chatId) return;
    try {
      await invoke("watch_chat", { chatId });
      await refreshChat();
    } catch (e) {
      status = "Error starting watcher: " + e;
    }
  }

  $effect(() => {
    const id = chatId; 
    setupWatcher();
  });

  onMount(() => {
    loadSender();

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        fullscreenIndex = null;
        contextMenu = null;
      }

      if (fullscreenIndex !== null) {
        if (e.key === 'ArrowRight') {
          e.preventDefault();
          nextImage();
        } else if (e.key === 'ArrowLeft') {
          e.preventDefault();
          prevImage();
        } else if (e.ctrlKey && e.key === '=') {
          e.preventDefault();
          applyZoom(0.6, lastMouseX, lastMouseY);
        } else if (e.ctrlKey && e.key === '-') {
          e.preventDefault();
          applyZoom(-0.6, lastMouseX, lastMouseY);
        } else if (e.ctrlKey && e.key === '0') {
          e.preventDefault();
          resetZoom();
        }
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('paste', handlePaste);

    let unlistenDrop: (() => void) | undefined;
    listen("tauri://drag-drop", async (event: any) => {
      const paths = event.payload.paths;
      for (const p of paths) {
        const baseName = p.split(/[\\\/]/).pop() || "file";
        const storedName = timestampPrefix() + baseName;
        try {
          await invoke("post_file_from_path", { chatId, sender, path: p, filename: storedName });
        } catch (e) {
          console.error("Drag-drop upload failed", e);
        }
      }
      await refreshChat();
    }).then(unlisten => unlistenDrop = unlisten);

    let unlistenChat: (() => void) | undefined;
    listen("chat-changed", () => {
      refreshChat();
    }).then(unlisten => unlistenChat = unlisten);

    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('paste', handlePaste);
      if (unlistenDrop) unlistenDrop();
      if (unlistenChat) unlistenChat();
    };
  });

  async function sendMessage() {
    if (!messageText.trim() || !chatId) return;
    
    try {
      await invoke("save_message", { 
        chatId, 
        sender, 
        text: messageText 
      });
      messageText = "";
      status = "Saved to disk!";
      await refreshChat();
    } catch (e) {
      status = "Error: " + e;
    }
  }

  function timestampPrefix(): string {
    const d = new Date();
    const p = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}_${p(d.getHours())}-${p(d.getMinutes())}-${p(d.getSeconds())}_`;
  }

  function uploadFile(file: File): Promise<void> {
    const storedName = timestampPrefix() + file.name;
    const reader = new FileReader();
    return new Promise((resolve) => {
      reader.onload = async () => {
        try {
          const arrayBuffer = reader.result as ArrayBuffer;
          const uint8Array = new Uint8Array(arrayBuffer);
          await invoke<string>("save_file", {
            chatId,
            sender,
            filename: storedName,
            data: Array.from(uint8Array),
          });
          status = `File ${storedName} mirrored!`;
        } catch (e) {
          status = "Error saving file: " + e;
        }
        resolve();
      };
      reader.onerror = () => {
        status = "Error reading file";
        resolve();
      };
      reader.readAsArrayBuffer(file);
    });
  }

  async function handleFileUpload(event: Event) {
    const input = event.target as HTMLInputElement;
    if (!input.files || input.files.length === 0) return;

    await uploadFile(input.files[0]);
    await refreshChat();
    input.value = "";
  }

  async function handlePaste(e: Event) {
    if (!chatId) return;
    const clipboardEvent = e as ClipboardEvent;

    const files = clipboardEvent.clipboardData?.files;
    if (files && files.length > 0) {
      clipboardEvent.preventDefault();
      for (const f of Array.from(files)) {
        await uploadFile(f);
      }
      await refreshChat();
      return;
    }

    try {
      const hasFiles = await invoke<boolean>("clipboard_has_files");
      if (!hasFiles) return;

      const paths = await invoke<string[]>("clipboard_read_files");
      if (!paths || paths.length === 0) return;

      clipboardEvent.preventDefault();
      for (const p of paths) {
        const baseName = p.split(/[\\\/]/).pop() || "file";
        const storedName = timestampPrefix() + baseName;
        status = `Posting ${storedName}...`;
        await invoke("post_file_from_path", { chatId, sender, path: p, filename: storedName });
      }
      status = "Pasted file(s) posted!";
      await refreshChat();
    } catch (err) {
      console.error("Paste from clipboard failed:", err);
    }
  }

  async function handleDrop(e: DragEvent) {
    e.preventDefault();
    e.stopPropagation();
    
    const files = e.dataTransfer?.files;
    if (files && files.length > 0) {
      for (const f of Array.from(files)) {
        await uploadFile(f);
      }
      await refreshChat();
    }
  }

  function handleDragOver(e: DragEvent) {
    e.preventDefault();
    e.stopPropagation();
  }

  // Custom cubic-bezier smooth scroll for better UX than native scrollTo
  function customSmoothScroll(element: HTMLElement, targetPos: number, duration: number = 600) {
    const startPos = element.scrollTop;
    const distance = targetPos - startPos;
    let startTime: number | null = null;

    function animation(currentTime: number) {
      if (startTime === null) startTime = currentTime;
      const timeElapsed = currentTime - startTime;
      const progress = Math.min(timeElapsed / duration, 1);
      const ease = 1 - Math.pow(1 - progress, 3);
      element.scrollTop = startPos + distance * ease;
      if (timeElapsed < duration) {
        requestAnimationFrame(animation);
      }
    }
    requestAnimationFrame(animation);
  }

  async function handleScroll(e: Event) {
    const target = e.target as HTMLElement;
    const isAtBottom = target.scrollHeight - target.scrollTop - target.clientHeight < 100;
    isAtBottomState = isAtBottom;

    if (target.scrollTop === 0 && visibleCount < allMessages.length && !isLoading) {
      isLoading = true;
      const startTime = Date.now();

      if (startTime < lastLoadEndTime + 1000 + lastLoadDuration) {
        isLoading = false;
        return;
      }

      const topMsgIdx = allMessages.indexOf(visibleMessages[0]);
      const viewportHeight = target.clientHeight;
      const batchSize = Math.floor(50 + 1.5 * visibleCount);
      visibleCount = Math.min(allMessages.length, visibleCount + batchSize);
      
      await tick();
      
      const topMsgEl = target.querySelector(`[data-msg-idx="${topMsgIdx}"]`) as HTMLElement;
      if (topMsgEl) {
        const targetScroll = topMsgEl.offsetTop - (viewportHeight * 0.8);
        customSmoothScroll(target, Math.max(0, targetScroll), 600);
      }

      const endTime = Date.now();
      lastLoadDuration = endTime - startTime;
      lastLoadEndTime = endTime;
      isLoading = false;
    }
  }

  function handleImageRightClick(e: MouseEvent, path: string) {
    e.preventDefault();
    contextMenu = { x: e.clientX, y: e.clientY, path };
  }

  function closeContextMenu() {
    contextMenu = null;
  }

  async function handleContextMenuAction(action: 'open' | 'folder' | 'delete') {
    if (!contextMenu) return;
    const path = contextMenu.path;
    
    try {
      if (action === 'open') {
        try {
          if (path.startsWith('http')) {
            await openUrl(path);
          } else {
            await openPath(path);
          }
          status = "Opening file...";
        } catch (e) {
          console.error(`Open failed for ${path}:`, e);
          status = "Open failed: " + e;
        }
      } else if (action === 'folder') {
        await revealItemInDir(path);
      } else if (action === 'delete') {
        if (confirm("Really delete this image file from disk?")) {
          await invoke("delete_file", { path });
          status = "File deleted from disk.";
          refreshChat();
        }
      }
    } catch (e) {
      status = "Action failed: " + e;
    }
    closeContextMenu();
  }
</script>

<main class="container" 
       ondragover={handleDragOver} 
       ondrop={handleDrop}>
  <div class="header">
    <a href="/" class="back-btn" title="Back to Chats">
      <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>
    </a>
    <h1 class="title">Chat: {chatId}</h1>
    <div style="width: 24px"></div>
  </div>

  <div class="config-row">
    <div class="field">
      <label for="sender-input">Sender</label>
      <input id="sender-input" bind:value={sender} onchange={saveSender} />
    </div>
    <div class="field" style="flex-direction: row; align-items: center; gap: 0.5rem; margin-left: 1rem;">
      <input type="checkbox" id="debug-toggle" bind:checked={debugMode} />
      <label for="debug-toggle">Debug Mode</label>
    </div>
  </div>

  <div class="chat-box" bind:this={chatBoxEl} onscroll={handleScroll}>
    {#if debugMode}
      <pre class="debug-view">{JSON.stringify(allMessages, null, 2)}</pre>
    {/if}
    
    {#if !debugMode && allMessages.length === 0}
      <div class="empty-state">No messages loaded yet...</div>
    {:else if !debugMode}
      {#each visibleMessages as msg, index}
        <!-- Use index from allMessages for data-msg-idx -->
        
        <div 
          class={`message ${outOfOrderFlags[allMessages.indexOf(msg)] ? 'out-of-order' : ''}`} 
          data-msg-idx={msgIdx}
        >
          <div class="meta">
            <strong class="author">{msg.sender}</strong>
            <span class="time">{msg.timestamp}</span>
          </div>
          {#if msg.type === 'text'}
            <div class="text">
              {#if msg.text}
                {@html parseMarkdown(msg.text)}
              {:else}
                <span class="text-empty">(empty message)</span>
              {/if}
            </div>
          {:else if msg.type === 'image'}
            {#if msg.isFile}
              <!-- Use a button for the file bubble to be A11y compliant -->
              <button 
                class="file-bubble"
                onclick={(e) => { e.stopPropagation(); handleImageRightClick(e, msg.filePath || ''); }}
                oncontextmenu={(e) => handleImageRightClick(e, msg.filePath || '')}
                aria-label="Open file details for {fileNameFromPath(msg.filePath)}">
                <div class="file-type-badge">{fileExt(msg.filePath).toUpperCase() || 'FILE'}</div>
                <div class="file-info">
                  <span class="file-name">{fileNameFromPath(msg.filePath)}</span>
                  <span class="file-size">{msg.fileSize !== undefined ? formatBytes(msg.fileSize) : 'not found on disk'}</span>
                </div>
              </button>
                        {:else if msg.base64}
              <button class="img-trigger" 
                onclick={() => {
                  fullscreenIndex = index;
                  resetZoom();
                  scrollToMessage(allMessages.indexOf(msg));
                }}
                onkeydown={(e) => e.key === "Enter" && (fullscreenIndex = index, resetZoom(), scrollToMessage(allMessages.indexOf(msg)))}
                oncontextmenu={(e) => handleImageRightClick(e, msg.filePath || "")}>
                <img 
                  src={msg.base64} 
                  alt="Chat image from {msg.sender}" 
                  class="chat-image" 
                />
              </button>
{:else if msg.loadError}
              <div class="image-error">
                ⚠ Image not found on disk:<br />
                <code>{fileNameFromPath(msg.filePath)}</code>
              </div>
            {:else}
              <div class="image-placeholder">Loading image...</div>
            {/if}
          {:else if msg.type === 'invalid'}
            <div class="invalid-message">
              <span class="invalid-label">Invalid message line</span>
              <div class="text">{@html parseMarkdown(msg.text)}</div>
            </div>
          {/if}
        </div>
      {/each}
    {/if}
  </div>

  <div class="input-row">
    <div class="textarea-wrapper" style="height: {textareaHeight}px">
      <textarea
        bind:value={messageText}
        class="message-input"
        placeholder="Type a message... (Shift+Enter = neue Zeile)"
        onkeydown={(e) => {
          if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
            e.preventDefault();
            sendMessage();
          }
        }}
      ></textarea>
      <div role="presentation" class="resize-handle" onmousedown={startResize}></div>
    </div>
    <button class="send-btn" onclick={sendMessage}>Send</button>
    <input type="file" onchange={handleFileUpload} id="file-upload" style="display:none" />
    <button class="attach-btn" onclick={() => document.getElementById('file-upload')?.click()} aria-label="Attach file">📎</button>
  </div>
  
  <p class="status">{status}</p>
</main>

<!-- Fullscreen Image Viewer Overlay -->
{#if fullscreenIndex !== null}
  
  <div role="presentation" 
    class="fullscreen-overlay" 
    onclick={(e) => { if (e.target === e.currentTarget) fullscreenIndex = null; }}
    onmousemove={(e) => {
      const rect = e.currentTarget.getBoundingClientRect();
      lastMouseX = e.clientX - (rect.left + rect.width / 2);
      lastMouseY = e.clientY - (rect.top + rect.height / 2);
    }}
    onwheel={(e) => {
      e.preventDefault();
      const delta = e.deltaY > 0 ? -0.2 : 0.2;
      applyZoom(delta, lastMouseX, lastMouseY);
    }}
  >
    <button class="close-btn" onclick={() => { fullscreenIndex = null; resetZoom(); }} aria-label="Close fullscreen">×</button>
    
    <div role="presentation" 
      class="image-viewport"
      onmousedown={(e) => {
        if (zoom <= 1) return;
        e.preventDefault();
        const startX = e.clientX - panX;
        const startY = e.clientY - panY;

        const onMouseMove = (moveEvent: MouseEvent) => {
          panX = moveEvent.clientX - startX;
          panY = moveEvent.clientY - startY;
        };

        const onMouseUp = () => {
          window.removeEventListener('mousemove', onMouseMove);
          window.removeEventListener('mouseup', onMouseUp);
        };

        window.addEventListener('mousemove', onMouseMove);
        window.addEventListener('mouseup', onMouseUp);
      }}
    >
      <img 
        src={fullscreenImg?.base64} 
        alt="Full size chat" 
        class="full-image" 
        style="transform: scale({zoom}) translate({panX / zoom}px, {panY / zoom}px); cursor: {zoom > 1 ? 'grab' : 'default'};"
      />
    </div>
    <div class="fullscreen-filename">
      {fileNameFromPath(img.filePath)}
    </div>
  </div>
{/if}

<!-- Image Context Menu -->
{#if contextMenu}
  <div role="presentation" class="menu-backdrop"
       onclick={closeContextMenu}
       oncontextmenu={(e) => { e.preventDefault(); closeContextMenu(); }}></div>
  <div role="presentation" class="context-menu" style="top: {contextMenu.y}px; left: {contextMenu.x}px" oncontextmenu={(e) => e.preventDefault()}>
    <div class="menu-item" role="button" tabindex="0" onkeydown={(e) => e.key === 'Enter' && handleContextMenuAction('open')} onclick={() => handleContextMenuAction('open')}>Open with default program</div>
    <div class="menu-item" role="button" tabindex="0" onkeydown={(e) => e.key === 'Enter' && handleContextMenuAction('folder')} onclick={() => handleContextMenuAction('folder')}>Open containing folder</div>
    <div class="menu-item delete" role="button" tabindex="0" onkeydown={(e) => e.key === 'Enter' && handleContextMenuAction('delete')} onclick={() => handleContextMenuAction('delete')}>Delete</div>
  </div>
{/if}

<style>
  .container {
    max-width: 100%;
    margin: 0 auto;
    padding: 2rem 2rem 0 2rem;
    display: flex;
    flex-direction: column;
    height: calc(100vh - 20px);
    position: relative;
    box-sizing: border-box;
  }

  .header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 1.5rem;
  }

  .title {
    margin: 0;
    font-size: 1.5rem;
  }

  .back-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: 0;
    background: var(--item-bg);
    color: var(--text-color);
    text-decoration: none;
    box-shadow: 0 2px 4px rgba(0,0,0,0.1);
    transition: background 0.2s;
    border: 1px solid var(--border-color);
  }

  .back-btn:hover {
    background: var(--item-hover);
  }

  .config-row {
    display: flex;
    gap: 1rem;
    margin-bottom: 1rem;
    justify-content: center;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    font-size: 0.8rem;
    font-weight: bold;
    color: var(--text-color);
  }

  .chat-box {
    flex-grow: 1;
    background: var(--item-bg);
    border: 1px solid var(--border-color);
    border-radius: 0;
    padding: 1rem;
    overflow-y: auto;
    margin-bottom: 0.5rem;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
    box-shadow: 0 2px 5px rgba(0,0,0,0.05);
  }

  .message {
    padding: 0.8rem;
    background: var(--item-bg);
    border: 1px solid var(--border-color);
    border-radius: 0;
    width: fit-content;
    max-width: 75%;
    align-self: flex-start;
    color: var(--text-color);
  }

  .message.out-of-order {
    background: #fff9c4;
    border: 1px solid #fbc02d;
    color: #1c1e21;
  }

  .invalid-message {
    background: #ffebeb;
    border: 1px solid #ffcdd2;
    padding: 0.5rem;
    border-radius: 0;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    color: #1c1e21;
  }

  .invalid-label {
    font-size: 0.6rem;
    text-transform: uppercase;
    color: #d32f2f;
    font-weight: bold;
    opacity: 0.8;
  }

  .meta {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 1rem;
    font-size: 0.7rem;
    color: var(--meta-color);
    margin-bottom: 0.3rem;
  }

  .author {
    color: var(--text-color);
  }

  .time {
    font-weight: normal;
    opacity: 0.8;
  }

  .text {
    word-break: break-word;
  }

  .text-empty {
    font-style: italic;
    opacity: 0.5;
  }

  .debug-view {
    white-space: pre-wrap;
    font-family: monospace;
    font-size: 0.7rem;
    color: var(--text-color);
    background: rgba(0,0,0,0.05);
    padding: 1rem;
    border-radius: 0;
  }

  .chat-image {
    max-width: 100%;
    max-height: 300px;
    border-radius: 0;
    display: block;
    margin-top: 0.5rem;
    cursor: zoom-in;
  }

  .image-placeholder {
    font-size: 0.8rem;
    color: var(--meta-color);
    font-style: italic;
    margin-top: 0.5rem;
  }

  .image-error {
    font-size: 0.8rem;
    color: #d32f2f;
    background: rgba(211, 47, 47, 0.08);
    border: 1px solid rgba(211, 47, 47, 0.35);
    border-radius: 0;
    padding: 0.5rem 0.75rem;
    margin-top: 0.5rem;
  }

  .image-error code {
    font-size: 0.75rem;
    word-break: break-all;
  }

  .file-bubble {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.6rem 0.9rem;
    margin-top: 0.4rem;
    border: 1px solid var(--border-color);
    border-radius: 0;
    background: var(--item-bg);
    cursor: pointer;
    transition: border-color 0.15s, background 0.15s;
    min-width: 220px;
    max-width: 100%;
    text-align: left;
    font: inherit;
    color: inherit;
  }

  .file-bubble:hover {
    border-color: var(--accent-color);
    background: var(--item-hover);
  }

  .file-type-badge {
    font-size: 0.65rem;
    font-weight: bold;
    letter-spacing: 0.05em;
    color: var(--accent-color);
    border: 1px solid var(--accent-color);
    border-radius: 0;
    padding: 0.25rem 0.4rem;
    white-space: nowrap;
  }

  .file-info {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    min-width: 0;
  }

  .file-name {
    font-size: 0.85rem;
    font-weight: 600;
    color: var(--text-color);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .file-size {
    font-size: 0.7rem;
    color: var(--meta-color);
  }

  .input-row {
    display: flex;
    gap: 0.5rem;
    align-items: flex-end;
    padding-bottom: 1rem;
  }

  .textarea-wrapper {
    position: relative;
    flex-grow: 1;
    display: flex;
  }

  .resize-handle {
    position: absolute;
    top: 0;
    right: 0;
    width: 12px;
    height: 12px;
    cursor: ns-resize;
    z-index: 10;
    background: linear-gradient(45deg, transparent 50%, var(--border-color) 50%);
    opacity: 0.6;
  }

  input {
    padding: 0.6rem;
    border: 1px solid var(--border-color);
    border-radius: 0;
    background: var(--item-bg);
    color: var(--text-color);
  }

  .input-row input {
    flex-grow: 1;
  }

  .input-row textarea.message-input {
    flex-grow: 1;
    width: 100%;
    height: 100%;
    padding: 0.6rem;
    border: 1px solid var(--border-color);
    border-radius: 0;
    background: var(--item-bg);
    color: var(--text-color);
    font: inherit;
    resize: none;
    min-height: 2.6rem;
  }

  button {
    padding: 0.6rem 1rem;
    cursor: pointer;
    border: none;
    border-radius: 0;
    transition: opacity 0.2s;
  }

  button:hover {
    opacity: 0.8;
  }

  .send-btn {
    background: var(--accent-color);
    color: white;
    font-weight: bold;
  }

  .attach-btn {
    background: var(--accent-color);
    color: white;
  }

  .status {
    position: absolute;
    bottom: 0.0rem;
    left: 0;
    right: 0;
    font-size: 0.65rem;
    color: var(--meta-color);
    text-align: center;
    opacity: 0.6;
    pointer-events: none;
  }

  .fullscreen-overlay {
    position: fixed;
    top: 0;
    left: 0;
    width: 100vw;
    height: 100vh;
    background: rgba(0,0,0,0.9);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
    overflow: hidden;
  }

  .image-viewport {
    position: relative;
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: zoom-out;
  }

  .full-image {
    max-width: 95%;
    max-height: 95%;
    object-fit: contain;
    box-shadow: 0 0 20px rgba(0,0,0,0.5);
    transition: transform 0.1s ease-out;
    will-change: transform;
  }

  .close-btn {
    position: absolute;
    top: 20px;
    right: 20px;
    background: rgba(255,255,255,0.2);
    color: white;
    font-size: 2rem;
    width: 50px;
    height: 50px;
    border-radius: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1001;
  }

  .fullscreen-filename {
    position: absolute;
    bottom: 20px;
    left: 50%;
    transform: translateX(-50%);
    background: rgba(0,0,0,0.6);
    color: white;
    padding: 0.5rem 1rem;
    font-size: 0.9rem;
    border: 1px solid rgba(255,255,255,0.3);
    pointer-events: none;
    white-space: nowrap;
  }

  .menu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1999;
  }

  .context-menu {
    position: fixed;
    background: var(--item-bg);
    border: 1px solid var(--border-color);
    border-radius: 0;
    box-shadow: 0 4px 12px rgba(0,0,0,0.15);
    z-index: 2000;
    min-width: 200px;
    overflow: hidden;
    padding: 4px 0;
    color: var(--text-color);
  }

  .menu-item {
    padding: 8px 12px;
    font-size: 0.9rem;
    cursor: pointer;
    transition: background 0.2s;
  }

  .menu-item:hover {
    background: var(--item-hover);
  }

  .menu-item.delete {
    color: #dc3545;
    border-top: 1px solid var(--border-color);
    margin-top: 4px;
  }
.img-trigger { background: none; border: none; padding: 0; cursor: pointer; display: block; }
</style>