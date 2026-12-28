import { rm } from 'node:fs/promises';
import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import JavaScriptObfuscator from 'javascript-obfuscator';
import { defineConfig, loadEnv, normalizePath } from 'vite';
import type { Plugin } from 'vite';

const legacyLinkKeys = {
  VITE_SOLACE_DISCORD_URL: 'VITE_ASTRA_DISCORD_URL',
  VITE_SOLACE_GITHUB_URL: 'VITE_ASTRA_GITHUB_URL',
  VITE_SOLACE_TERMS_URL: 'VITE_ASTRA_TERMS_URL',
};

const publicEnvKeys = [
  'VITE_SOLACE_DISCORD_CLIENT_ID',
  'VITE_SOLACE_DISCORD_SERVER_ASSETS',
  'VITE_SOLACE_COSMETICS_BETA',
  ...Object.keys(legacyLinkKeys),
];

function productionObfuscation(): Plugin {
  let appSource: string;
  return {
    name: 'solace:obfuscate',
    configResolved(config) {
      appSource = `${normalizePath(config.root)}/src/`;
    },
    renderChunk: {
      order: 'post',
      handler(code, chunk) {
        if (!chunk.moduleIds.some((id) => normalizePath(id).startsWith(appSource))) return;
        const result = JavaScriptObfuscator.obfuscate(code, {
          target: 'browser-no-eval',
          compact: true,
          controlFlowFlattening: true,
          controlFlowFlatteningThreshold: 0.7,
          deadCodeInjection: true,
          deadCodeInjectionThreshold: 0.3,
          stringArray: true,
          stringArrayEncoding: ['rc4'],
          stringArrayThreshold: 0.9,
          // Keep generated asset paths available for Vite's chunk hashing.
          reservedStrings: ['^\\./', '^\\.\\./', '^/assets/', '^!~\\{'],
          sourceMap: false,
        });
        return { code: result.getObfuscatedCode(), map: null };
      },
    },
  };
}

export default defineConfig(({ mode }) => mode === 'website' ? {
  base: '/',
  root: 'website',
  publicDir: '../public',
  envPrefix: [],
  build: {
    outDir: '../dist',
    emptyOutDir: true,
  },
} : {
  base: '/',
  plugins: [
    react(),
    {
      name: 'solace:exclude-website-installer',
      apply: 'build',
      async writeBundle({ dir }) {
        if (dir) await rm(resolve(dir, 'downloads', 'Solace-Setup.exe'), { force: true });
      },
    },
    {
      name: 'solace:public-environment',
      config(config) {
        const env = loadEnv(mode, config.envDir || config.root || '.', [
          ...publicEnvKeys,
          ...Object.values(legacyLinkKeys),
        ]);
        for (const [key, legacyKey] of Object.entries(legacyLinkKeys)) {
          if (!env[key]?.trim() && env[legacyKey]) env[key] = env[legacyKey];
        }
        return {
          define: Object.fromEntries(publicEnvKeys.map((key) => [
            `import.meta.env.${key}`, JSON.stringify(env[key]) ?? 'undefined',
          ])),
        };
      },
    },
    ...(mode === 'production' ? [productionObfuscation()] : []),
  ],
  envPrefix: [],
  build: {
    outDir: 'dist-launcher',
    sourcemap: false,
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: 'viewer-vendor', test: /node_modules[/\\](?:three|skinview3d|skinview-utils)[/\\]/, priority: 10 },
            { name: 'vendor', test: /node_modules/ },
          ],
        },
      },
    },
  },
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] },
  },
});
