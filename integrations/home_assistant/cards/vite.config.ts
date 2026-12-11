import { defineConfig } from 'vite';
import { fileURLToPath } from 'node:url';

export default defineConfig({
    publicDir: false,
    build: {
        outDir: fileURLToPath(new URL('../../../custom_components/registros_camaras_v2/frontend', import.meta.url)),
        emptyOutDir: true,
        lib: {
            entry: fileURLToPath(new URL('./cards.ts', import.meta.url)),
            formats: ['es'],
            fileName: () => 'consignas-cards.js',
        },
        target: 'es2022',
    },
});
