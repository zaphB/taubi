<script lang="ts">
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

  let { 
    allMessages = $bindable([]), 
    visibleCount = $bindable(50), 
    debugMode = $bindable(false),
    outOfOrderFlags = [],
    onImageClick = (msg: Message, index: number) => {},
    onImageRightClick = (e: MouseEvent, path: string) => {},
    onContextMenuAction = async (action: 'open' | 'folder' | 'delete') => {},
    formatBytes = (n?: number) => "",
    fileNameFromPath = (path?: string) => "",
    fileExt = (path?: string) => "",
    parseMarkdown = (text: string | undefined) => "",
    loadImage = (idx: number) => {},
  } = $props();

  let visibleMessages = $derived(allMessages.slice(-visibleCount));

  function lazyLoadAction(node: HTMLElement, msg: any) {
    const observer = new IntersectionObserver((entries) => {
      if (entries[0].isIntersecting) {
        // Only trigger load if the message is still in a state that needs loading
        // This check must happen INSIDE the observer callback because the 
        // msg object might have been updated by the time the element enters viewport
        if (!msg.base64 && !msg.loadError) {
          loadImage(msg);
        }
        observer.unobserve(node);
      }
    }, { rootMargin: '100px' });


    observer.observe(node);
    return {
      destroy() {
        observer.disconnect();
      }
    };
  }
</script>

<div class="chat-box">
  {#if debugMode}
    <pre class="debug-view">{JSON.stringify(allMessages, null, 2)}</pre>
  {/if}
  
  {#if !debugMode && allMessages.length === 0}
    <div class="empty-state">No messages loaded yet...</div>
  {:else if !debugMode}
    {#each visibleMessages as msg, index}
      {@const msgIdx = allMessages.length - visibleMessages.length + index}
      <div 
        class={`message ${outOfOrderFlags[msgIdx] ? 'out-of-order' : ''}`} 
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
            <button 
              class="file-bubble"
              onclick={(e) => { e.stopPropagation(); onImageRightClick(e, msg.filePath || ''); }}
              oncontextmenu={(e) => onImageRightClick(e, msg.filePath || '')}
              aria-label="Open file details for {fileNameFromPath(msg.filePath)}">
              <div class="file-type-badge">{fileExt(msg.filePath).toUpperCase() || 'FILE'}</div>
              <div class="file-info">
                <span class="file-name">{fileNameFromPath(msg.filePath)}</span>
                <span class="file-size">{msg.fileSize !== undefined ? formatBytes(msg.fileSize) : 'not found on disk'}</span>
              </div>
            </button>
          {:else if msg.base64}
            <button class="img-trigger" 
              onclick={() => onImageClick(msg, msgIdx)}
              onkeydown={(e) => e.key === "Enter" && onImageClick(msg, msgIdx)}
              oncontextmenu={(e) => onImageRightClick(e, msg.filePath || "")}>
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
            <div class="image-placeholder" use:lazyLoadAction={msg}>Loading image...</div>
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

<style>
  .chat-box {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    padding: 1rem 0;
  }

  .debug-view {
    white-space: pre-wrap;
    font-family: monospace;
    font-size: 0.8rem;
    padding: 1rem;
    background: var(--item-bg);
    color: var(--text-color);
    border: 1px solid var(--border-color);
  }

  .empty-state {
    text-align: center;
    color: var(--meta-color);
    margin-top: 2rem;
    font-style: italic;
  }

  .message {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    padding: 0.5rem 0;
    border-bottom: 1px solid var(--border-color);
  }

  .meta {
    display: flex;
    gap: 0.8rem;
    font-size: 0.75rem;
    color: var(--meta-color);
    margin-bottom: 0.2rem;
  }

  .author {
    color: var(--text-color);
    font-weight: bold;
  }

  .text {
    font-size: 0.95rem;
    line-height: 1.4;
    color: var(--text-color);
    white-space: pre-wrap;
  }

  .text-empty {
    opacity: 0.5;
    font-style: italic;
  }

  .out-of-order {
    border-left: 3px solid #e67e22;
    padding-left: 0.5rem;
  }

  .img-trigger {
    background: none;
    border: none;
    padding: 0;
    cursor: zoom-in;
    text-align: left;
  }

  .chat-image {
    max-width: 300px;
    max-height: 300px;
    border: 1px solid var(--border-color);
    display: block;
  }

  .file-bubble {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.5rem;
    background: var(--item-bg);
    border: 1px solid var(--border-color);
    color: var(--text-color);
    cursor: pointer;
    text-align: left;
    width: fit-content;
  }

  .file-bubble:hover {
    background: var(--item-hover);
  }

  .file-type-badge {
    background: var(--accent-color);
    color: white;
    font-size: 0.6rem;
    font-weight: bold;
    padding: 0.1rem 0.3rem;
    text-transform: uppercase;
  }

  .file-info {
    display: flex;
    flex-direction: column;
    font-size: 0.8rem;
  }

  .file-name {
    font-weight: bold;
  }

  .file-size {
    font-size: 0.7rem;
    color: var(--meta-color);
  }

  .image-error {
    font-size: 0.8rem;
    color: #dc3545;
    padding: 0.5rem;
    border: 1px dashed #dc3545;
    width: fit-content;
  }

  .image-placeholder {
    font-size: 0.8rem;
    color: var(--meta-color);
    font-style: italic;
  }

  .invalid-message {
    padding: 0.5rem;
    background: rgba(220, 53, 69, 0.1);
    border-left: 3px solid #dc3545;
  }

  .invalid-label {
    font-size: 0.7rem;
    color: #dc3545;
    font-weight: bold;
    margin-bottom: 0.2rem;
    display: block;
  }
</style>
