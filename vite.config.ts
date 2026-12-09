import inertia from '@inertiajs/vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { defineConfig } from 'vite-plus';

export default defineConfig({
    plugins: [laravel({ input: 'resources/js/app.tsx', detectTls: false }), inertia(), react()],
    lint: { ignorePatterns: ['public/**', 'storage/**', 'target/**', '.local/**'] },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        ignorePatterns: ['**/*.md', 'public/**', 'resources/views/**'],
    },
    server: { host: '127.0.0.1', watch: { ignored: ['**/storage/**', '**/target/**'] } },
});
