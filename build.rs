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
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="*" name="DDNetLauncher" type="win32"/>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#;
    resource.set_manifest(manifest);
    if let Err(error) = resource.compile() {
        eprintln!("failed to compile Windows resources: {error}");
        std::process::exit(1);
    }
}
