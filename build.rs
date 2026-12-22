//! 构建脚本：在 Windows 可执行文件中嵌入应用图标与版本元数据。

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // 构建脚本编译并在宿主上运行；必须检查目标三元组的 OS，而不是宿主的 cfg。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/icon.ico");
    resource.set("ProductName", "DDNet Launcher");
    resource.set("FileDescription", "DDNet Launcher");
    resource.set("CompanyName", "DDNet Launcher Team");
    resource.set("FileVersion", &version);
    resource.set("ProductVersion", &version);
    resource.set("LegalCopyright", "MIT License");
    if let Err(error) = resource.compile() {
        eprintln!("failed to compile Windows resources: {error}");
        std::process::exit(1);
    }
}
