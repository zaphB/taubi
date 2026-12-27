import { get } from 'svelte/store';

export interface ImageLoadResult {
  success: boolean;
  base64?: string;
  error?: any;
}

export type LoadFn = (item: any) => Promise<ImageLoadResult>;

/**
 * ImageLoader manages the sequential loading of media files to prevent 
 * overloading the Tauri bridge (IPC) and the backend.
 * 
 * IMPLEMENTED (Dec 2026):
 * - Sequential Queue: Ensures only one image is requested from the backend at a time.
 * - Stable Keying: Tracks items by filePath to avoid redundant requests for the same file.
 * - Base64 Cache: Stores loaded images in memory to allow instant recovery 
 *   after chat refreshes without re-hitting the backend.
 * - UI Stability: Using filePath as a key prevents images from "jumping" or 
 *   disappearing when the message list is updated.
 */
export class ImageLoader {
  private queue: any[] = [];
  private processing = new Set<string>(); 
  private _isLoading = false;
  private loadFn: LoadFn;
  
  // Cache for successfully loaded images: filePath -> base64
  private cache = new Map<string, string>();

  constructor(loadFn: LoadFn) {
    this.loadFn = loadFn;
  }

  private getStableKey(item: any): string {
    return item.filePath || JSON.stringify(item);
  }

  // Get cached base64 data if available
  getCached(path: string): string | undefined {
    return this.cache.get(path);
  }

  // Store successfully loaded base64 data
  setCached(path: string, b64: string): void {
    this.cache.set(path, b64);
  }

  async queueLoad(item: any): Promise<void> {
    const key = this.getStableKey(item);
    
    // We always allow queueing because the loadFn handles 
    // whether it actually needs to fetch or just use the cache.
    if (!this.processing.has(key)) {
      this.processing.add(key);
      this.queue.push(item);
      this.processQueue();
    }
  }

  private async processQueue(): Promise<void> {
    if (this._isLoading || this.queue.length === 0) return;
    
    this._isLoading = true;
    const item = this.queue.shift()!;
    const key = this.getStableKey(item);
    
    try {
      await this.loadFn(item);
    } catch (e) {
      console.error(`Queue load failed for item:`, e);
    } finally {
      this.processing.delete(key);
      this._isLoading = false;
      this.processQueue();
    }
  }

  get queueLength() {
    return this.queue.length;
  }

  get isLoading() {
    return this._isLoading;
  }
}
