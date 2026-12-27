import { describe, it, expect, vi } from 'vitest';
import { ImageLoader } from './imageLoader';

describe('ImageLoader', () => {
  it('should load images sequentially', async () => {
    const loadOrder: number[] = [];
    const loadFn = async (idx: number) => {
      // Simulate network delay
      await new Promise(resolve => setTimeout(resolve, 10));
      loadOrder.push(idx);
      return { success: true };
    };

    const loader = new ImageLoader(loadFn);
    
    // Queue 3 images
    loader.queueLoad(1);
    loader.queueLoad(2);
    loader.queueLoad(3);

    // Wait for all to finish (max 1s)
    await new Promise(resolve => {
      const check = setInterval(() => {
        if (loader.queueLength === 0 && !loader.isLoading) {
          clearInterval(check);
          resolve(true);
        }
      }, 10);
      setTimeout(() => clearInterval(check), 1000);
    });

    expect(loadOrder).toEqual([1, 2, 3]);
  });

  it('should not load the same image twice if already in queue', async () => {
    const loadCount = vi.fn().mockResolvedValue({ success: true });
    const loader = new ImageLoader(loadCount);

    loader.queueLoad(1);
    loader.queueLoad(1);
    loader.queueLoad(1);

    await new Promise(resolve => {
      const check = setInterval(() => {
        if (loader.queueLength === 0 && !loader.isLoading) {
          clearInterval(check);
          resolve(true);
        }
      }, 10);
    });

    expect(loadCount).toHaveBeenCalledTimes(1);
  });

  it('should continue processing queue after an error', async () => {
    const loadOrder: number[] = [];
    const loadFn = async (idx: number) => {
      if (idx === 1) throw new Error('Load failed');
      loadOrder.push(idx);
      return { success: true };
    };

    const loader = new ImageLoader(loadFn);

    loader.queueLoad(1);
    loader.queueLoad(2);

    await new Promise(resolve => {
      const check = setInterval(() => {
        if (loader.queueLength === 0 && !loader.isLoading) {
          clearInterval(check);
          resolve(true);
        }
      }, 10);
    });

    expect(loadOrder).toEqual([2]);
  });
});
