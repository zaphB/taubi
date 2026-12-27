
/**
 * Updates a specific message within a state array using its unique ID.
 * 
 * IMPLEMENTED (Dec 2026):
 * - ID-based lookup: Since Svelte state objects are often cloned or replaced 
 *   during updates (e.g. in refreshChat), object-reference equality (m === target) 
 *   is unreliable. Using a stable 'id' ensures the correct message is updated 
 *   even if the array was rebuilt.
 */
export function updateMessageInArray(array: any[], targetMsg: any, updates: any) {
  const idx = array.findIndex(m => m.id === targetMsg.id);
  if (idx === -1) return { success: false, index: -1 };
  
  array[idx] = { ...array[idx], ...updates };
  return { success: true, index: idx };
}
