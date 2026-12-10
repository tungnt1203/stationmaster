import { defineConfig } from '@rsbuild/core';
import { pluginReact } from '@rsbuild/plugin-react';

// `dist/` is committed: the Rust crate embeds it, so apps using the panel
// don't need Node.
export default defineConfig({
  plugins: [pluginReact()],
  html: { title: 'Admin' },
  output: { assetPrefix: '/admin/', legalComments: 'none' },
  server: {
    base: '/admin',
    proxy: { '/admin/api': target(), '/api': target() },
  },
});

function target() {
  return process.env.API_URL ?? 'http://localhost:5150';
}
