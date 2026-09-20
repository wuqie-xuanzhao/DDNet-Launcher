# Debug Session: tauri-transparent-stall

## 状态

[OPEN]

## 插桩完成

- `src-tauri/src/main.rs`：`_dbg` 日志函数 + setup_app / safety net 关键节点
- `src/App.tsx`：`_dbg` 日志函数 + window.show effect / render entry 节点
- `src/main.tsx`：模块执行 / root.render 节点
- `index.html`：HTML script start 节点
- Debug Server 运行中：http://127.0.0.1:7777
- 日志文件：`e:\Coding\DDNet\DDNet-Manager\.dbg\trae-debug-log-tauri-transparent-stall.ndjson`

## 初步发现（第一轮复现）

- 后端 `setup_app` 在 0s 完成，15s 安全网正常触发
- 前端 React 首次渲染发生在 **389s**（约 6.5 分钟后）
- `win.show()` 在 React 挂载后才调用
- 结论：**瓶颈在 Vite dev server 向 WebView2 交付 React 应用的过程**

## 第二轮复现

- HTML script start：64.322s
- main.tsx 模块执行：266.524s（距 HTML 202s）
- React 渲染 + win.show：几乎瞬间完成
- 瓶颈分为两段：Vite 启动/就绪（~64s） + main.tsx 转译交付（~202s）

## 第三轮复现（症状变化：无响应卡住，任务栏图标变默认）

- Vite server listening：8.720s（Vite 本身启动快）
- 后端 setup_app：18.339s
- 首次 HTML script start：20.621s
- 首次 main.tsx 执行：25.584s
- 首次 App render：25.594s
- 首次 win.show resolved：28.598s
- **关键变化：首次显示仅需 ~28s，但页面被多次重载（26s, 27s, 28s, 60s, 79s...）**
- 问题呈现**间歇性**：有时 28s 显示，有时 266s/389s 才显示
- 推测：WebView2 在 dev 模式下加载 localhost 不稳定，可能触发重试/重载

## 已应用修复

- `vite.config.ts`：
  - `optimizeDeps.include` 补充 `react`、`react-dom`
  - `optimizeDeps.force: true` 强制在启动时完成预打包
  - `server.hmr` 显式指定 `ws://127.0.0.1:5183`，减少 HMR 连接异常导致的重载
  - `esbuild.logOverride` 减少噪音
- 保留插桩，等待 post-fix 验证

## 现象

- `make tauri-dev` 启动后，DDNet Manager shell initialized 后窗口仍是透明框
- 需要等待数分钟才显示内容
- 之前已经应用过三种缓解措施：`optimizeDeps.include`、`visible:false` + 延迟 `window.show()`、React.lazy 代码分割
- 1412 WebView2 报错在关闭时出现，但与透明框问题可能无关

## 假设

1. Vite dev server optimizeDeps 预打包未完成，前端主线程阻塞
2. React lazy 代码分割模块加载延迟，首屏渲染被挂起
3. 后端/前端 `window.show()` 触发时机问题
4. WebView2 渲染进程/GPU 合成问题导致透明框
5. 启动时某个 Tauri command 同步阻塞

## 验证计划

1. 在 App.tsx 挂载关键路径插入 debug 日志上报
2. 在 main.rs 关键路径插入 debug 日志上报
3. 启动 Debug Server 收集日志
4. 用户复现问题，收集时间线
5. 根据日志确定根因

## 环境

- OS: Windows 11 Pro
- Tauri v2 + React 19 + Vite 8
- 前端 dev server via `bun run dev`
