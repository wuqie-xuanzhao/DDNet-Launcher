.PHONY: build build-release run dev check check-lint check-lint-fix fmt test rust-test rust-check clean version-show version-check bump-version deps-check deps-upgrade deps-bump installer portable portable-unix package-windows

ifeq ($(OS),Windows_NT)
SHELL := pwsh.exe
.SHELLFLAGS := -NoProfile -ExecutionPolicy Bypass -Command
endif

# 由 Make 环境安全导出给脚本，避免把用户输入直接拼进 PowerShell 命令文本。
export TAG PKG VER

CARGO := cargo

build:
	$(CARGO) build --workspace

build-release:
	$(CARGO) build --workspace --release

installer: build-release
	pwsh.exe -NoProfile -File scripts/build_installer.ps1 $(if $(strip $(VERSION)),-Version '$(VERSION)',) $(if $(strip $(OUTPUT_DIR)),-OutputDir '$(OUTPUT_DIR)',); exit $$LASTEXITCODE

portable: build-release
	pwsh.exe -NoProfile -File scripts/build_portable.ps1 $(if $(strip $(VERSION)),-Version '$(VERSION)',) $(if $(strip $(OUTPUT_DIR)),-OutputDir '$(OUTPUT_DIR)',); exit $$LASTEXITCODE

# 注意：nsh 0.11 仅提供 Windows 平台运行时，Unix UI 适配完成前禁止生成不可用产物。
portable-unix:
	@echo "portable-unix 当前不可用：nsh 0.11 缺少 Linux/macOS 平台运行时。" >&2
	@exit 1

# 顺序产出便携 ZIP 与安装器；两者共享 build-release 前置目标，无并行时按声明顺序执行。
package-windows: portable installer

run:
	$(CARGO) run --bin ddnet-launcher

dev:
	$(CARGO) run --bin ddnet-launcher

check:
	$(CARGO) check --workspace --all-targets

check-lint:
	$$bash = @('D:\Scoop\apps\git\current\bin\bash.exe', 'C:\Program Files\Git\bin\bash.exe', 'C:\Program Files\Git\usr\bin\bash.exe') | Where-Object { Test-Path $$_ } | Select-Object -First 1; if (-not $$bash) { $$bash = 'bash' }; & $$bash scripts/check_lint.sh

check-lint-fix:
	$$bash = @('D:\Scoop\apps\git\current\bin\bash.exe', 'C:\Program Files\Git\bin\bash.exe', 'C:\Program Files\Git\usr\bin\bash.exe') | Where-Object { Test-Path $$_ } | Select-Object -First 1; if (-not $$bash) { $$bash = 'bash' }; & $$bash scripts/check_lint.sh --fix

fmt:
	$(CARGO) fmt --all

test:
	$(CARGO) test --workspace

rust-test:
	$(CARGO) test --workspace

rust-check:
	$(CARGO) check --workspace --all-targets

clean:
	$(CARGO) clean
	if (Test-Path .nsh) { Remove-Item .nsh -Recurse -Force }

version-show:
	pwsh.exe -NoProfile -File scripts/version.ps1 show; exit $$LASTEXITCODE

version-check:
	pwsh.exe -NoProfile -File scripts/version.ps1 check; exit $$LASTEXITCODE

bump-version:
	pwsh.exe -NoProfile -File scripts/version.ps1 bump $(if $(strip $(VERSION)),-Version '$(VERSION)',) $(if $(strip $(PART)),-Part '$(PART)',) $(if $(strip $(BUILD)),-Build '$(BUILD)',) $(if $(filter 1,$(DRY_RUN)),-DryRun,); exit $$LASTEXITCODE

deps-check:
	pwsh.exe -NoProfile -File scripts/deps.ps1 check $(if $(filter 1,$(OFFLINE)),-Offline,); exit $$LASTEXITCODE

deps-upgrade:
	pwsh.exe -NoProfile -File scripts/deps.ps1 upgrade $(if $(filter 1,$(OFFLINE)),-Offline,) $(if $(filter 1,$(SKIP_CHECK)),-SkipCheck,); exit $$LASTEXITCODE

deps-bump:
	pwsh.exe -NoProfile -File scripts/deps.ps1 bump-package $$env:PKG $$env:VER $(if $(filter 1,$(OFFLINE)),-Offline,) $(if $(filter 1,$(SKIP_CHECK)),-SkipCheck,) $(if $(filter 1,$(DRY_RUN)),-DryRun,); exit $$LASTEXITCODE
