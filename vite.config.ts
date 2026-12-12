import { defineConfig } from 'vite-plus';

export default defineConfig({
    lint: { ignorePatterns: ['storage/**', 'target/**', '.local/**', 'custom_components/**/frontend/**'] },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        ignorePatterns: ['**/*.md', 'package-lock.json', 'custom_components/**/frontend/**'],
    },
});
