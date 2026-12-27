
import { describe, it, expect, vi } from 'vitest';
import { ImageLoader } from './imageLoader';
import { updateMessageInArray } from './messageUtils';

describe('Image Loading Integration', () => {
  it('should complete the full cycle from queue to array update', async () => {
    // 1. Setup state
    const msg = { id: 'msg-1', filePath: '/tmp/test.png', type: 'image' };
    const allMessages = [msg];
    
    // 2. Mock the Tauri invoke behavior
    const mockInvoke = vi.fn().mockResolvedValue('base64-data');

    // 3. Define the load function (matching the logic in +page.svelte)
    const loadFn = async (m: any) => {
      if (m.filePath) {
        const b64 = await mockInvoke('get_image_base64', { path: m.filePath });
        const result = updateMessageInArray(allMessages, m, { base64: b64, loadError: false });
        return result.success ? { success: true } : { success: false };
      }
      return { success: false };
    };

    // 4. Execute via Loader
    const loader = new ImageLoader(loadFn);
    await loader.queueLoad(msg);

    // Wait for queue to empty
    while (loader.isLoading || loader.queueLength > 0) {
      await new Promise(resolve => setTimeout(resolve, 10));
    }

    // 5. Verify results
    expect(mockInvoke).toHaveBeenCalledWith('get_image_base64', { path: '/tmp/test.png' });
    expect(allMessages[0].base64).toBe('base64-data');
    expect(allMessages[0].loadError).toBe(false);
  });
});
