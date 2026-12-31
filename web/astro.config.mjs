import { defineConfig } from "astro/config";
export default defineConfig({
  site: process.env.SITE_URL || 'http://localhost:8080',
  output: 'static', trailingSlash: 'never',
  build: { format: 'file' }
});
