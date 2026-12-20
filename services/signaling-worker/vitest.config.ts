import { cloudflareTest } from "@cloudflare/vitest-pool-workers";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [
    cloudflareTest({
      wrangler: { configPath: "./wrangler.jsonc" },
      // Latest compatibility date supported by the pool's bundled workerd.
      miniflare: { compatibilityDate: "2026-08-22" },
    }),
  ],
});
