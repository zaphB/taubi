<script lang="ts">
  /**
   * Chat View Page
   * 
   * IMPLEMENTATION NOTES (Dec 2026):
   * - BINARY UPLOADS: Files are sent as Uint8Array. Using Array.from() to convert
   *   them to JSON arrays blocks the main thread and causes memory crashes.
   * - DEBOUNCED REFRESH: refreshChat is debounced to prevent UI flickers and
   *   IPC overload during mass uploads.
   * - IMAGE STABILITY: Uses a custom ImageLoader with a Base64 cache and 
   *   retry logic to handle files that are still being written to disk.
   * 
   * This page displays a specific chat's messages and allows sending new messages
   * and posting files to the local filesystem.
   */
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { save } from "@tauri-apps/plugin-dialog";
  import { openUrl, revealItemInDir, openPath } from "@tauri-apps/plugin-opener";
  import { onMount, tick } from "svelte";
  import { page } from '$app/stores';
  import { updateMessageInArray } from '$lib/messageUtils';
  import { marked } from 'marked';
  import DOMPurify from 'dompurify';
  import katex from 'katex';
  import 'katex/dist/katex.min.css';
  import * as pdfjs from 'pdfjs-dist';
  import pdfjsWorker from 'pdfjs-dist/build/pdf.worker.mjs?url';
  import MessageView from '$lib/components/MessageView.svelte';
  import { ImageLoader } from '$lib/imageLoader';
  // Set up PDF.js worker
  pdfjs.GlobalWorkerOptions.workerSrc = pdfjsWorker;
  type Message = {
    id?: string;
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
    return path?.split(/[\\/]/).pop() || '';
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
  let chatPath = $state("");
  let messageText = $state("");
  let sender = $state("User");
  let allMessages = $state<Message[]>([]);
  let visibleCount = $state(50);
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
// debugMode removed
  let chatBoxEl = $state<HTMLElement | null>(null);
  let imageScale = $state(1);
  let messageInputEl = $state<HTMLTextAreaElement | null>(null);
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
  async function fetchChatPath() {
    try {
      chatPath = await invoke<string>("get_chat_path", { chatId });
    } catch (e) {
      console.error("Failed to fetch chat path:", e);
    }
  }
  async function handleSaveAs() {
    if (!fullscreenImg?.filePath) return;
    try {
      const destPath = await save({
        filters: [{ name: "Files", extensions: [fileExt(fullscreenImg.filePath)] }],
        defaultPath: fileNameFromPath(fullscreenImg.filePath)
      });
      if (destPath) {
        await invoke("save_file_to_location", { sourcePath: fullscreenImg.filePath, destPath });
        alert("File saved successfully!");
      }
    } catch (e) {
      console.error("Save As failed:", e);
    }
  }
  async function loadSender() {
    try {
      sender = await invoke<string>("load_sender");
    } catch (e) {
      console.error("Failed to load sender:", e);
    }
  }

  async function loadImageScale() {
    try {
      imageScale = await invoke<number>("load_chat_image_scale", { id: chatId });
    } catch (e) {
      console.error("Failed to load image scale:", e);
    }
  }

  async function saveImageScale() {
    try {
      await invoke("save_chat_image_scale", { id: chatId, scale: imageScale });
    } catch (e) {
      console.error("Failed to save image scale:", e);
    }
  }

  async function saveSender() {
    try {
      sender = await invoke<string>("save_sender", { sender });
    } catch (e) {
      console.error("Failed to save sender:", e);
    }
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
      processed = processed.replace(/\$\$([\s\S]+?)\$\$/g, (_m, tex) => stash(renderKatex(tex, true)));
      processed = processed.replace(/\$([^$\n]+?)\$/g, (_m, tex) => stash(renderKatex(tex, false)));
      const html = marked.parse(processed, { breaks: true });
      if (typeof html !== 'string') {
        console.warn("marked.parse returned non-string:", html);
        return text;
      }
      // Chat files are posted from other hosts and must never execute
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
  async function scrollToBottomIfNear() {
    if (!chatBoxEl) return;
    const wasAtBottom = (chatBoxEl.scrollHeight - chatBoxEl.scrollTop - chatBoxEl.clientHeight < 150);
    // Use requestAnimationFrame to ensure the browser has performed the layout pass
    // for newly rendered images/content before we calculate scrollHeight.
    requestAnimationFrame(async () => {
      await tick();
      if (wasAtBottom && chatBoxEl) {
        chatBoxEl.scrollTop = chatBoxEl.scrollHeight;
      }
    });
  }
  let refreshTimeout: number | null = null;
  async function debouncedRefreshChat() {
    if (refreshTimeout) clearTimeout(refreshTimeout);
    refreshTimeout = window.setTimeout(async () => {
      await refreshChat();
      refreshTimeout = null;
    }, 100);
  }
  async function refreshChat() {
    if (!chatId) return;
    try {
      const loaded = await invoke<Message[]>("load_chat", { chatId });
      // Store current state to preserve base64/loadError across refreshes
      const previousMessages = allMessages;
      allMessages = loaded.map((m, i) => {
        const stableId = m.id || m.filePath || `msg-${m.timestamp}-${i}`;
        const prev = previousMessages.find(pm => pm.id === stableId);
        return { 
          ...m, 
          id: stableId,
          base64: prev?.base64 || m.base64,
          loadError: prev?.loadError ?? m.loadError
        };
      });
      await scrollToBottomIfNear();
    } catch (e) {
      status = "Error loading chat: " + e;
    }
  }
    const loader = new ImageLoader(async (msg) => {
    console.log(`[ImageLoader] Processing message:`, msg);
    if (!msg) {
      console.warn(`[ImageLoader] No message provided`);
      return { success: false };
    }
    if (msg.type !== 'image') {
      console.log(`[ImageLoader] Msg is not an image`);
      return { success: false };
    }
    if (msg.base64) {
      console.log(`[ImageLoader] Msg already has base64`);
      return { success: false };
    }
    if (msg.loadError) {
      console.log(`[ImageLoader] Msg has loadError`);
      return { success: false };
    }
    try {
      if (msg.filePath) {
        // 1. Check if we have a cached version of this file
        const cachedB64 = loader.getCached(msg.filePath);
        if (cachedB64) {
          console.log(`[ImageLoader] Using cached version for ${msg.filePath}`);
          const result = updateMessageInArray(allMessages, msg, { base64: cachedB64, loadError: false });
          if (!result.success) {
            console.warn(`[ImageLoader] Could not find message with ID ${msg.id} in array`);
            return { success: false };
          }
          await scrollToBottomIfNear();
          return { success: true };
        }
        console.log(`[ImageLoader] Loading filePath: ${msg.filePath}`);
        const ext = fileExt(msg.filePath);
        if (isDisplayableImage(msg.filePath)) {
          // Try to load with a retry mechanism in case the file is still being written by the backend
          let b64 = null;
          let attempts = 0;
          while (attempts < 3) {
            try {
              b64 = await invoke<string>("get_image_base64", { path: msg.filePath });
              break;
            } catch (e) {
              attempts++;
              console.warn(`[ImageLoader] Load attempt ${attempts} failed for ${msg.filePath}, retrying...`);
              await new Promise(r => setTimeout(r, 200 * attempts));
            }
          }
          if (!b64) throw new Error(`Failed to load image after ${attempts} attempts`);
          console.log(`[ImageLoader] Successfully loaded image`);
          // Save to cache
          loader.setCached(msg.filePath, b64);
          const result = updateMessageInArray(allMessages, msg, { base64: b64, loadError: false });
          if (!result.success) {
            console.warn(`[ImageLoader] Could not find message with ID ${msg.id} in array`);
            return { success: false };
          }
          await scrollToBottomIfNear();
          return { success: true };
        } else if (ext === 'pdf') {
          // Similar retry logic for PDFs
          let b64 = null;
          let attempts = 0;
          while (attempts < 3) {
            try {
              b64 = await invoke<string>("get_file_base64", { path: msg.filePath });
              break;
            } catch (e) {
              attempts++;
              console.warn(`[ImageLoader] PDF load attempt ${attempts} failed for ${msg.filePath}, retrying...`);
              await new Promise(r => setTimeout(r, 200 * attempts));
            }
          }
          if (!b64) throw new Error(`Failed to load PDF after ${attempts} attempts`);
          // Check cache for PDF preview
          const cachedPreview = loader.getCached(msg.filePath);
          if (cachedPreview) {
            console.log(`[ImageLoader] Using cached PDF preview for ${msg.filePath}`);
            const result = updateMessageInArray(allMessages, msg, { base64: cachedPreview, loadError: false });
            if (!result.success) {
              console.warn(`[ImageLoader] Could not find message with ID ${msg.id} in array`);
              return { success: false };
            }
            await scrollToBottomIfNear();
            return { success: true };
          }
          const preview = await generatePdfPreview(b64);
          console.log(`[ImageLoader] Successfully loaded PDF preview`);
          if (preview) {
            loader.setCached(msg.filePath, preview);
          }
          const result = updateMessageInArray(allMessages, msg, { 
            base64: preview || undefined, 
            loadError: !preview, 
            isFile: !preview 
          });
          if (!result.success) {
            console.warn(`[ImageLoader] Could not find message with ID ${msg.id} in array`);
            return { success: false };
          }
          await scrollToBottomIfNear();
          return { success: true };
        }
      }
    } catch (e) {
      console.error(`[ImageLoader] Failed to load message:`, e);
      updateMessageInArray(allMessages, msg, { loadError: true });
      return { success: false, error: e };
    }
    return { success: false };
  });
  function queueImageLoad(msg: any) {
    console.log(`[ImageLoader] Queueing message:`, msg);
    loader.queueLoad(msg);
  }
  async function setupWatcher() {
    if (!chatId) return;
    try {
      await invoke("watch_chat", { chatId });
      await debouncedRefreshChat();
    } catch (e) {
      status = "Error starting watcher: " + e;
    }
  }
  $effect(() => {
    const id = chatId; 
    setupWatcher();
  $effect(() => {
    saveImageScale();
  });
  });
  onMount(() => {
    tick().then(() => messageInputEl?.focus());
    loadImageScale();
    tick().then(() => messageInputEl?.focus());
    loadSender();
    fetchChatPath();
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        fullscreenIndex = null;
        contextMenu = null;
      }
      if (e.ctrlKey && e.key === 's') {
        e.preventDefault();
        handleSaveAs();
      } else if (fullscreenIndex !== null) {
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
        const baseName = p.split(/[\\/]/).pop() || "file";
        const storedName = timestampPrefix() + baseName;
        try {
          await invoke("post_file_from_path", { chatId, sender, path: p, filename: storedName });
        } catch (e) {
          console.error("Drag-drop upload failed", e);
        }
      }
      await debouncedRefreshChat();
    }).then(unlisten => unlistenDrop = unlisten);
    let unlistenChat: (() => void) | undefined;
    listen("chat-changed", () => {
      debouncedRefreshChat();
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
    const newMsg: Message = {
      id: crypto.randomUUID(),
      sender,
      timestamp: new Date().toISOString(),
      text: messageText,
      type: 'text'
    };
    // Optimistic Update: Add to list immediately
    allMessages = [...allMessages, newMsg];
    const currentText = messageText;
    messageText = "";
    // Scroll to the new message immediately
    await tick();
    if (chatBoxEl) {
      requestAnimationFrame(() => {
        chatBoxEl.scrollTop = chatBoxEl.scrollHeight;
      });
    }
    try {
      await invoke("save_message", { 
        chatId, 
        sender, 
        text: currentText 
      });
      status = "Saved to disk!";
      // No need for full refreshChat() here, already added optimistically
    } catch (e) {
      status = "Error: " + e;
      // Rollback on error
      allMessages = allMessages.filter(m => m !== newMsg);
      messageText = currentText;
    }
  }
  function timestampPrefix(): string {
    const d = new Date();
    const p = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}_${p(d.getHours())}-${p(d.getMinutes())}-${p(d.getSeconds())}_`;
  }
  async function uploadFile(file: File | Blob): Promise<void> {
    const fileName = (file as File).name || 'pasted_image.png';
    const storedName = timestampPrefix() + fileName;
    const reader = new FileReader();
    return new Promise((resolve) => {
      reader.onload = async () => {
        try {
          const arrayBuffer = reader.result as ArrayBuffer;
          const uint8Array = new Uint8Array(arrayBuffer);
          await invoke<string>("post_media_file", {
            chatId,
            sender,
            filename: storedName,
            data: uint8Array,
          });
          status = `File ${storedName} posted!`;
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
      await debouncedRefreshChat();
      return;
    }
    // Handle image blobs (e.g. from screenshots)
    const items = clipboardEvent.clipboardData?.items;
    if (items) {
      let hasImages = false;
      for (const item of Array.from(items)) {
        if (item.type.startsWith('image/')) {
          const blob = item.getAsFile();
          if (blob) {
            hasImages = true;
            await uploadFile(blob);
          }
        }
      }
      if (hasImages) {
        clipboardEvent.preventDefault();
        await debouncedRefreshChat();
        return;
      }
    }
    try {
      const hasFiles = await invoke<boolean>("clipboard_has_files");
      if (!hasFiles) return;
      const paths = await invoke<string[]>("clipboard_read_files");
      if (!paths || paths.length === 0) return;
      clipboardEvent.preventDefault();
      for (const p of paths) {
        const baseName = p.split(/[\\/]/).pop() || "file";
        const storedName = timestampPrefix() + baseName;
        status = `Posting ${storedName}...`;
        await invoke("post_file_from_path", { chatId, sender, path: p, filename: storedName });
      }
      status = "Pasted file(s) posted!";
      await debouncedRefreshChat();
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
      await debouncedRefreshChat();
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
      const topMsgIdx = allMessages.length - visibleCount;
      const viewportHeight = target.clientHeight;
      const batchSize = Math.floor(50 + 1.5 * visibleCount);
      visibleCount = Math.min(allMessages.length, visibleCount + batchSize);
      await tick();
      const topMsgEl = target.querySelector(`[data-msg-idx="${topMsgIdx}"]`) as HTMLElement;
      if (topMsgEl) {
        const targetScroll = topMsgEl.offsetTop - (viewportHeight * 0.8);
        // Ensure the scroll happens AFTER the browser has calculated the new layout
        requestAnimationFrame(() => {
          customSmoothScroll(target, Math.max(0, targetScroll), 600);
        });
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
          debouncedRefreshChat();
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
    <h1 class="title" title={chatPath || chatId}>{chatPath || chatId}</h1>
    <div style="width: 24px"></div>
  </div>
  <div class="config-row">
    <div class="field">
      <label for="sender-input">Sender</label>
      <input id="sender-input" bind:value={sender} onchange={saveSender} />
    </div>
    <div class="field" style="flex-direction: row; align-items: center; gap: 0.5rem; margin-left: 1rem;">
      <label for="img-scale">Image Scale:</label>
      <input type="range" id="img-scale" min="0.2" max="5" step="0.1" bind:value={imageScale} style="width: 100px;" />
      <span class="scale-value">{(imageScale ?? 1.0).toFixed(1)}x</span>
    </div>
  </div>
  <div class="message-view-wrapper" bind:this={chatBoxEl} onscroll={handleScroll}>
    <MessageView 
      imageScale={imageScale}
      bind:allMessages
      bind:visibleCount
      {outOfOrderFlags}
      {formatBytes}
      {fileNameFromPath}
      {fileExt}
      {parseMarkdown}
      loadImage={queueImageLoad}
      onImageClick={(msg, index) => {
        fullscreenIndex = index;
        resetZoom();
        scrollToMessage(allMessages.indexOf(msg));
      }}
      onImageRightClick={handleImageRightClick}
      onContextMenuAction={handleContextMenuAction}
    />
  </div>
  <div class="input-row">
    <div class="textarea-wrapper" style="height: {textareaHeight}px">
      <textarea
        bind:this={messageInputEl}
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
      {fileNameFromPath(fullscreenImg?.filePath)}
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
  .scale-value {
    font-size: 0.8rem;
    color: var(--meta-color);
    margin-left: 0.3rem;
  }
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
  .message-view-wrapper {
    flex-grow: 1;
    overflow-y: auto;
    position: relative;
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
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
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
    width: 95%;
    height: 95%;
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
    border: 1px solid rgba(255,255,0.3);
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
</style>