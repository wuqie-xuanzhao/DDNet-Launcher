//! 构建脚本：在 Windows 可执行文件中嵌入应用图标与版本元数据。

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // 构建脚本编译并在宿主上运行；必须检查目标三元组的 OS，而不是宿主的 cfg。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/icon.ico");
    resource.set("ProductName", "DDNet Manager");
    resource.set("FileDescription", "DDNet Manager");
    resource.set("CompanyName", "DDNet Manager Team");
    resource.set("LegalCopyright", "MIT License");
    if let Err(error) = resource.compile() {
        eprintln!("failed to compile Windows resources: {error}");
        std::process::exit(1);
    }
}
