import { act, renderHook } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { queryClient } from '@/lib/queryClient';
import { useOrganizationChanges } from '../useOrganizationChanges';

const pushes = vi.hoisted(() => new Map<string, () => void>());
vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({
    subscribe: (type: string, handler: () => void) => {
      pushes.set(type, handler);
      return () => pushes.delete(type);
    },
  }),
}));

it('asks again for everything on screen when the organization changed', () => {
  const invalidate = vi.spyOn(queryClient, 'invalidateQueries');
  const { unmount } = renderHook(() => useOrganizationChanges());
  expect(invalidate).not.toHaveBeenCalled();
  act(() => pushes.get(MessageType.ORGANIZATION_CHANGED)?.());
  expect(invalidate).toHaveBeenCalledTimes(1);
  unmount();
  expect(pushes.size).toBe(0);
});
