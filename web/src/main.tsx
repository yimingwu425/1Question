import React from 'react';
import { createRoot } from 'react-dom/client';
import './theme.css';
import './shared-ui.css';
import './app-shell.css';
import './packs.css';
import { App } from './AppShell';
import { ErrorBoundary } from './ErrorBoundary';
export { App };
const root = document.getElementById('root');
if (root)
  createRoot(root).render(
    <React.StrictMode>
      <ErrorBoundary
        fullPage
        title="1Question 暂时无法显示"
        description="应用在渲染时遇到意外错误。你可以尝试重新恢复界面，或刷新整个页面。"
      >
        <App />
      </ErrorBoundary>
    </React.StrictMode>,
  );
