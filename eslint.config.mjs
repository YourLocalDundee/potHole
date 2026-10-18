import { defineConfig, globalIgnores } from "eslint/config";
import nextVitals from "eslint-config-next/core-web-vitals";
import nextTs from "eslint-config-next/typescript";

const eslintConfig = defineConfig([
  ...nextVitals,
  ...nextTs,
  {
    rules: {
      // Pictures are store product photos from other sites and QR codes, and the phone app has no
      // Next.js image server, so plain <img> is used on purpose.
      "@next/next/no-img-element": "off",
    },
  },
  // Override default ignores of eslint-config-next.
  globalIgnores([
    // Default ignores of eslint-config-next:
    ".next/**",
    "out/**",
    "build/**",
    "next-env.d.ts",
    // Desktop and phone app builds
    "desktop/dist/**",
    "desktop/app/**",
    "mobile/dist/**",
    "mobile/android/**",
    "release/**",
  ]),
]);

export default eslintConfig;
