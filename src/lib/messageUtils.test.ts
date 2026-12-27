
import { describe, it, expect } from 'vitest';
import { updateMessageInArray } from './messageUtils';

describe('messageUtils', () => {
  it('should update message by ID even if object reference changed', () => {
    const msg1 = { id: '1', text: 'hello' };
    const msg2 = { id: '2', text: 'world' };
    const array = [msg1, msg2];
    
    // simulate a cloned object (like what happens in Svelte or after a refresh)
    const target = { ...msg1 };
    
    const result = updateMessageInArray(array, target, { text: 'updated' });
    
    expect(result.success).toBe(true);
    expect(array[0].text).toBe('updated');
  });

  it('should return failure if ID not found', () => {
    const array = [{ id: '1', text: 'hello' }];
    const target = { id: '2', text: 'world' };
    
    const result = updateMessageInArray(array, target, { text: 'updated' });
    
    expect(result.success).toBe(false);
    expect(result.index).toBe(-1);
  });
});
