import { defineConfig, type Plugin } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import postcss from 'postcss';
import postcssCascadeLayers from '@csstools/postcss-cascade-layers';

function flattenCascadeLayers(): Plugin {
  const processor = postcss([postcssCascadeLayers()]);
  return {
    name: 'flatten-cascade-layers',
    enforce: 'post',
    async generateBundle(_options, bundle) {
      for (const item of Object.values(bundle)) {
        if (item.type !== 'asset' || !item.fileName.endsWith('.css')) {
          continue;
        }
        const css =
          typeof item.source === 'string' ? item.source : Buffer.from(item.source).toString('utf8');
        if (!css.includes('@layer')) {
          continue;
        }
        const result = await processor.process(css, { from: item.fileName });
        item.source = result.css;
      }
    },
  };
}

export default defineConfig({
  plugins: [tailwindcss(), svelte(), flattenCascadeLayers()],
  clearScreen: false,
  build: {
    target: 'safari13',
  },
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
});
