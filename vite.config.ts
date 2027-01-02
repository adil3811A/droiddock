import preact from "@preact/preset-vite";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [preact()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { target: ["es2022", "safari16"], reportCompressedSize: false },
  test: { environment: "happy-dom", include: ["src/**/*.test.{ts,tsx}", "packaging/*.test.mjs"] },
});
