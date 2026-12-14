import { defineConfig } from 'vitest/config';

export default defineConfig({
  // Test the TypeScript module before resolving the executable index.js shim.
  resolve: { extensions: ['.ts', '.mts', '.js', '.mjs', '.json'] },
  test: {
    globals: true,
    environment: 'node',
    include: ['tests/**/*.test.ts'],
    coverage: {
      provider: 'v8',
      reporter: ['text', 'json', 'html'],
      include: ['*.ts'],
      exclude: ['tests/**', 'dist/**', 'node_modules/**'],
    },
  },
});

