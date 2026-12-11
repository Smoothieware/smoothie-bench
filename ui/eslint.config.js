// ESLint flat configuration: the recommended JavaScript, TypeScript and Vue error rules.
import js from '@eslint/js';
import pluginVue from 'eslint-plugin-vue';
import globals from 'globals';
import tseslint from 'typescript-eslint';

export default tseslint.config(
    { ignores: ['dist/**'] },
    js.configs.recommended,
    ...tseslint.configs.recommended,
    ...pluginVue.configs['flat/essential'],
    {
        files: ['**/*.{ts,vue}'],
        languageOptions: { globals: { ...globals.browser, ...globals.worker }, parserOptions: { parser: tseslint.parser, extraFileExtensions: ['.vue'] } },
        // TypeScript already reports undefined names; page components are named after their page.
        rules: {
            'no-undef': 'off', 'vue/multi-word-component-names': 'off',
            '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_', varsIgnorePattern: '^_' }],
        },
    },
);
