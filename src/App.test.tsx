import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { defaultAppSettings } from "./lib/settings";

const changeSettings = vi.fn();
const handleBrowse = vi.fn();
const handleClientPathChange = vi.fn();
const handlePrimaryAction = vi.fn();
const handleValidate = vi.fn();
const minimizeWindow = vi.fn();
const closeWindow = vi.fn();
const hideWindow = vi.fn();
const showWindow = vi.fn(async () => undefined);
const saveSettings = vi.fn();
const selectClientType = vi.fn();

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    close: closeWindow,
    minimize: minimizeWindow,
    hide: hideWindow,
    show: showWindow
  })
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => vi.fn())
}));

vi.mock("@tauri-apps/plugin-process", () => ({
  exit: vi.fn(async () => undefined)
}));

vi.mock("./lib/tauri", () => ({
  isTauriRuntime: () => false
}));

vi.mock("./hooks/useAppSettings", () => ({
  useAppSettings: () => ({
    appSettings: defaultAppSettings,
    savedAppSettings: defaultAppSettings,
    settingsError: null,
    settingsState: "idle",
    changeSettings,
    saveSettings
  })
}));

vi.mock("./hooks/useAutoUpdate", () => ({
  useAutoUpdate: () => ({
    autoUpdate: null,
    autoUpdateError: null,
    autoUpdateState: "disabled"
  })
}));

vi.mock("./hooks/useClientLauncher", () => ({
  useClientLauncher: () => ({
    clientPath: "",
    errorMessage: null,
    handleBackgroundValidationError: vi.fn(),
    handleBrowse,
    handleClientPathChange,
    handlePrimaryAction,
    handleValidate,
    launchReadiness: {
      client: null,
      can_launch: false,
      running: false,
      status_label: "未设置",
      user_message: "未设置默认客户端",
      blocking_reasons: ["没有默认客户端记录"],
      checked_at: null
    },
    launcherState: "unconfigured",
    selectedClient: null,
    selectedClientTypeId: "qmclient",
    selectClientType
  })
}));

describe("App launcher shell", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  afterEach(() => {
    cleanup();
  });

  it("renders the DDNet launcher shell", () => {
    render(<App />);

    expect(document.querySelector("#ddnet-launcher")).toBeInTheDocument();
    expect(screen.getByLabelText("DDNet Manager 首页")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "全部游戏" })).toBeInTheDocument();
    expect(screen.getAllByText("DDNet").length).toBeGreaterThan(0);
  });

  it("keeps DDNet community and website actions in the launcher social rail", () => {
    render(<App />);

    // 默认 tab 是 DDNet，社交链接含官网 / Workshop / Steam / GitHub（无 QQ 群）
    expect(screen.getByRole("link", { name: "访问 DDNet 官方网站" })).toHaveAttribute("href", "https://ddnet.org/");
    expect(screen.getByRole("link", { name: "访问 DDRace Workshop" })).toHaveAttribute("href", "https://ddrace.cn/");
    expect(screen.getByRole("link", { name: "打开 Steam 商店页" })).toHaveAttribute("href", "https://store.steampowered.com/app/412220/DDNet/");
  });

  it("opens the integrated settings panel with section navigation", async () => {
    render(<App />);

    fireEvent.click(screen.getByRole("button", { name: "设置" }));

    // SettingsDialog 是 React.lazy 加载，需用 findBy 等待异步挂载
    expect(await screen.findByRole("dialog", { name: "设置" })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "客户端" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "下载" })).toBeInTheDocument();
  });

  it("lets users click a game card from the library list", () => {
    render(<App />);

    fireEvent.click(screen.getByRole("button", { name: "全部游戏" }));
    fireEvent.click(screen.getAllByRole("button", { name: "选择 DDNet" })[0]);

    expect(screen.getByText("官方发行版")).toBeInTheDocument();
  });

  it("keeps the exit confirmation dialog above its backdrop", async () => {
    render(<App />);

    fireEvent.click(screen.getByRole("button", { name: "关闭" }));

    // ConfirmExitModal 是 React.lazy 加载，需用 findBy 等待异步挂载
    expect(await screen.findByText("关闭启动器")).toBeInTheDocument();
    const backdrop = document.querySelector("#exit-modal-backdrop");
    const content = document.querySelector("#exit-modal-content");

    expect(backdrop).toHaveClass("z-0");
    expect(content).toHaveClass("z-10");
  });

  it("minimizes the window when confirming the default close action", async () => {
    render(<App />);

    fireEvent.click(screen.getByRole("button", { name: "关闭" }));
    // ConfirmExitModal 是 React.lazy 加载，需用 findBy 等待"确 认"按钮出现
    const confirmButton = await screen.findByRole("button", { name: "确 认" });
    fireEvent.click(confirmButton);

    expect(hideWindow).toHaveBeenCalledTimes(1);
    expect(closeWindow).not.toHaveBeenCalled();
  });
});
