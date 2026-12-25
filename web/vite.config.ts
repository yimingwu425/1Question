import { defineConfig, type UserConfig } from 'vite';
import react from '@vitejs/plugin-react';

const disableNodeWebStorage = Boolean(
  (
    globalThis as {
      process?: { allowedNodeEnvironmentFlags?: ReadonlySet<string> };
    }
  ).process?.allowedNodeEnvironmentFlags?.has('--no-experimental-webstorage'),
);
const workerExecArgv = disableNodeWebStorage ? ['--no-experimental-webstorage'] : [];

const config: UserConfig & { test?: Record<string, unknown> } = {
  plugins: [react()],
  server: { proxy: { '/api': 'http://127.0.0.1:4317' } },
  build: { outDir: 'dist' },
  test: {
    poolOptions: {
      forks: { execArgv: workerExecArgv },
      threads: { execArgv: workerExecArgv },
    },
  },
};

export default defineConfig(config);
