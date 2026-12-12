import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { realDataPlugin } from './server/plugin';

export default defineConfig({
    plugins: [realDataPlugin(), react(), tailwindcss()],
});
