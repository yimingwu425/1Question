// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { App } from './main';

afterEach(() => {
  cleanup();
  history.replaceState(null, '', '/');
  localStorage.clear();
  document.documentElement.removeAttribute('data-theme');
  vi.unstubAllGlobals();
});

test('starts on the requested page and retains exactly four destinations and theme', async () => {
  history.replaceState(null, '', '/#/packs');
  vi.stubGlobal(
    'fetch',
    vi.fn(
      async () =>
        new Response(
          JSON.stringify({
            subjects: [],
            questions: [],
            total: 0,
            points: [],
            chapters: [],
            sample: {},
          }),
        ),
    ),
  );
  render(<App />);
  expect(screen.getByText('1Question')).toBeTruthy();
  expect(screen.getByRole('heading', { name: '数据包管理' })).toBeTruthy();
  expect(screen.getByRole('navigation').querySelectorAll('button')).toHaveLength(4);
  expect(screen.queryByRole('combobox', { name: '外观' })).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '切换为深色' }));
  fireEvent.click(screen.getByRole('button', { name: '题库挑题' }));
  await waitFor(() =>
    expect(screen.getByRole('button', { name: '题库挑题' }).getAttribute('aria-current')).toBe(
      'page',
    ),
  );
  expect(location.hash).toBe('#/bank');
  expect(document.documentElement.dataset.theme).toBe('dark');
});
