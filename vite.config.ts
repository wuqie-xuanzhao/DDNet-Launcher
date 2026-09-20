import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath, URL } from "node:url";
import type { Plugin } from "vite";

const ignoredWatchGlobs = ["**/src-tauri/**", "**/tmp/tauri-update-smoke/**"];

// #region debug-point A:vite-debug-plugin
function debugVitePlugin(): Plugin {
  const _dbg = (m: string, d?: Record<string, unknown>) => {
    try {
      void fetch("http://127.0.0.1:7777/event", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ sessionId: "tauri-transparent-stall", runId: "pre", hypothesisId: "A", location: "vite.config.ts", msg: `[DEBUG] ${m}`, data: d ?? {}, ts: Date.now() })
      }).catch(() => {});
    } catch { /* noop */ }
  };
  return {
    name: "debug-vite",
    configureServer(server) {
      _dbg("configureServer called");
      server.httpServer?.once("listening", () => {
        _dbg("Vite server listening", { port: server.config.server.port });
      });
    },
    buildStart() {
      _dbg("buildStart");
    },
    transform(code, id) {
      if (id.includes("main.tsx") || id.includes("App.tsx")) {
        _dbg("transform", { id, size: code.length });
      }
      return null;
    }
  };
}
// #endregion

export default defineConfig({
  plugins: [debugVitePlugin(), react(), tailwindcss()],
  clearScreen: false,
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url))
    }
  },
  server: {
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
    watch: {
      ignored: ignoredWatchGlobs
    },
    // Tauri + WebView2 在 Windows 下 HMR WebSocket 偶发不稳定，
    // 导致页面反复重载/长时间空白。显式指定固定端口与 ws 协议，
    // 减少自动探测带来的连接异常。
    hmr: {
      protocol: "ws",
      host: "127.0.0.1",
      port: 5183
    }
  },
  envPrefix: ["VITE_", "TAURI_"],
  // 预打包大依赖：dev server 启动时由 esbuild 一次性编译，避免 WebView2
  // 首屏加载每个模块都触发按需编译（在资源紧张时累计到数分钟）。
  optimizeDeps: {
    // 预打包所有首屏会加载的依赖：dev server 启动时由 esbuild 一次性编译，
    // 避免 WebView2 首屏加载每个模块都触发按需编译（在资源紧张时累计到数分钟）。
    // 特别把 react/react-dom 加入预打包：之前遗漏，它们是 main.tsx 最先请求的模块。
    include: [
      "react",
      "react-dom",
      "framer-motion",
      "lucide-react",
      "@tauri-apps/api",
      "@tauri-apps/plugin-dialog",
      "@tauri-apps/plugin-process",
      "@tauri-apps/plugin-updater",
      "@radix-ui/react-collapsible",
      "@radix-ui/react-separator",
      "radix-ui",
      "sonner",
      "class-variance-authority",
      "clsx",
      "tailwind-merge"
    ],
    // 开发环境下立即触发一次预打包扫描，减少首屏等待。
    force: true
  },
  esbuild: {
    // 减少 esbuild 日志噪音，避免污染 dev 终端。
    logOverride: { "this-is-undefined-in-esm": "silent" }
  },
  build: {
    target: "es2022",
    minify: "esbuild",
    sourcemap: false,
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL("index.html", import.meta.url)),
        "tray-menu": fileURLToPath(new URL("tray-menu.html", import.meta.url))
      }
    }
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/test/setup.ts"],
    globals: false,
    css: true
  }
});
