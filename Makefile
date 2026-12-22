.PHONY: build build-release run dev check check-lint check-lint-fix fmt test rust-test rust-check clean

SHELL := powershell.exe
.SHELLFLAGS := -NoProfile -ExecutionPolicy Bypass -Command

CARGO := cargo

build:
	$(CARGO) build --workspace

build-release:
	$(CARGO) build --workspace --release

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
