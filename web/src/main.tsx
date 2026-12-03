import React from 'react';
import { createRoot } from 'react-dom/client';
import './theme.css';
import './shared-ui.css';
import './app-shell.css';
import './packs.css';
import { App } from './AppShell';
export { App };
const root = document.getElementById('root');
if (root)
  createRoot(root).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
