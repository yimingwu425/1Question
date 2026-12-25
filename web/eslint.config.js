import { defineConfig } from 'eslint/config';
import tseslint from 'typescript-eslint';
export default defineConfig([
  { ignores: ['dist/**','node_modules/**'] },
  { files:['**/*.ts','**/*.tsx'], languageOptions:{parser:tseslint.parser},
    plugins:{'@typescript-eslint':tseslint.plugin},rules:{
      'no-debugger':'error','no-unreachable':'error','no-dupe-keys':'error','no-duplicate-case':'error',
      'no-unsafe-finally':'error','no-fallthrough':'error','use-isnan':'error',
      '@typescript-eslint/no-duplicate-enum-values':'error',
      '@typescript-eslint/no-extra-non-null-assertion':'error'
    }
  }
]);
