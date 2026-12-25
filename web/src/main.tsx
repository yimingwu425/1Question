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
      <ErrorBoundary fullPage title="1Question 界面暂时无法显示">
        <App />
      </ErrorBoundary>
    </React.StrictMode>,
  );
