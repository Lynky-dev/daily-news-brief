import { defineConfig } from 'vitest/config';

// The site is served by GitHub Pages from /docs. The daily job writes docs/data/news.json,
// so the build must never empty that folder.
export default defineConfig({
  base: './',
  build: { outDir: '../docs', emptyOutDir: false, assetsDir: 'assets' },
  test: { include: ['test/**/*.test.ts'] },
});
