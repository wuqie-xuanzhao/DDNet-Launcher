//! 阶段二/三功能的端到端与故障注入测试。
//!
//! 覆盖统计/诊断导出、下载中断续传与 416 回退、配置应用失败回滚、
//! 自更新归档安全解压。

use crate::download::{download_asset_to_file, DownloadFileRequest};
use crate::registry::NewPlaySession;
use crate::service::config_profiles::ConfigProfileStore;
use crate::service::Backend;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::tempdir;

fn write_file(path: &std::path::Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("创建父目录");
    }
    fs::write(path, content).expect("写入测试文件");
}

#[test]
fn stats_and_diagnostics_export_end_to_end_with_redaction() {
    let temp = tempdir().expect("临时目录");
    let data_root = temp.path().join("data");
    let cache_dir = temp.path().join("cache");
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");
    let started = 1_700_000_000_i64;
    let session_id = backend
        .registry
        .start_play_session(NewPlaySession {
            client_installation_id: Some("client-e2e"),
            client_name: "DDNet Test",
            client_id: "ddnet",
            version: Some("19.0"),
            executable_path: "C:/Games/DDNet/DDNet.exe",
            started_at: started,
            last_seen_at: started,
        })
        .expect("写入会话")
        .expect("会话 ID");
    backend
        .registry
        .finish_play_session(session_id, started + 120)
        .expect("结束会话");

    let stats_path = temp.path().join("exports/stats.json");
    let stats_text = backend
        .export_playtime_stats(Some(&stats_path.to_string_lossy()))
        .expect("导出统计");
    assert_eq!(stats_text, crate::paths::normalize_path_text(&stats_path));
    let stats: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&stats_path).expect("读取统计"))
            .expect("统计 JSON");
    assert_eq!(stats["schema_version"], 1);
    assert_eq!(stats["total_seconds"], 120);
    assert_eq!(stats["total_sessions"], 1);
    assert_eq!(stats["clients"][0]["client_id"], "ddnet");
    assert_eq!(stats["clients"][0]["version"], "19.0");
    assert_eq!(stats["sessions"][0]["client_name"], "DDNet Test");

    let log_dir = data_root.join("logs");
    write_file(
        &log_dir.join("launcher.log"),
        "[2026-01-01T00:00:00Z] [ERROR] test: title_token=super-secret-token\n[2026-01-01T00:00:01Z] [INFO] test: normal diagnostic line\n",
    );
    write_file(
        &data_root.join("update-helper.log"),
        "[2026-01-01T00:00:02Z] helper: password=helper-secret\n",
    );
    let diagnostics_path = temp.path().join("exports/diagnostics.json");
    backend
        .export_diagnostics(Some(&diagnostics_path.to_string_lossy()))
        .expect("导出诊断");
    let diagnostics_text = fs::read_to_string(&diagnostics_path).expect("读取诊断");
    assert!(!diagnostics_text.contains("super-secret-token"));
    assert!(!diagnostics_text.contains("helper-secret"));
    assert!(diagnostics_text.contains("已脱敏"));
    assert!(diagnostics_text.contains("normal diagnostic line"));
    let diagnostics: serde_json::Value =
        serde_json::from_str(&diagnostics_text).expect("诊断 JSON");
    assert_eq!(diagnostics["open_play_sessions"], 0);
    assert_eq!(
        diagnostics["paths"]["data_root"],
        crate::paths::normalize_path_text(&data_root)
    );
    assert_eq!(
        diagnostics["download_recoveries"],
        serde_json::json!(backend
            .list_download_job_recoveries(None)
            .map(|jobs| jobs.len())
            .unwrap_or(0))
    );
}

fn accept_with_timeout(listener: &TcpListener) -> TcpStream {
    if let Err(error) = listener.set_nonblocking(true) {
        panic!("无法设置测试监听为非阻塞：{error}");
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                return stream;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    panic!("等待测试下载连接超时");
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("测试监听接受连接失败：{error}"),
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> String {
    let mut request = Vec::new();
    let mut buffer = [0_u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let Ok(read) = stream.read(&mut buffer) else {
            break;
        };
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
        if request.len() > 64 * 1024 {
            break;
        }
    }
    String::from_utf8_lossy(&request).to_string()
}

fn spawn_interrupted_then_full_server() -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("绑定测试端口");
    let address = listener.local_addr().expect("测试地址");
    let handle = thread::spawn(move || {
        for index in 0..2 {
            let mut stream = accept_with_timeout(&listener);
            let request = read_http_request(&mut stream);
            if index == 0 {
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabcd",
                    )
                    .expect("写入中断响应");
            } else {
                assert!(
                    request.to_ascii_lowercase().contains("range: bytes=4-"),
                    "续传请求应携带 Range，实际请求：{request}"
                );
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabcdefgh",
                    )
                    .expect("写入完整响应");
            }
        }
    });
    (format!("http://{address}/asset.bin"), handle)
}

#[test]
fn download_e2e_recovers_from_interrupted_stream_and_resumes() {
    crate::local_smoke::with_local_smoke_test_env(true, || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("测试运行时");
        runtime.block_on(async {
            let temp = tempdir().expect("临时目录");
            let cache_path = temp.path().join("asset.bin");
            let part_path = crate::download::net::part_file_path(&cache_path);
            let (url, server) = spawn_interrupted_then_full_server();
            let request = DownloadFileRequest {
                asset_url: &url,
                cache_path: &cache_path,
                expected_size: 8,
                route: None,
                candidate_urls: &[],
                extra_hosts: &[],
            };
            let first = download_asset_to_file(request, None, |_| true).await;
            assert!(first.is_err(), "中断的流必须返回错误");
            assert_eq!(
                fs::read(&part_path).map(|bytes| bytes.len()).unwrap_or(0),
                4,
                "中断后应保留已下载的 .part 分片"
            );
            let request = DownloadFileRequest {
                asset_url: &url,
                cache_path: &cache_path,
                expected_size: 8,
                route: None,
                candidate_urls: &[],
                extra_hosts: &[],
            };
            download_asset_to_file(request, None, |_| true)
                .await
                .expect("重试应从 .part 续传并完成");
            assert_eq!(fs::read(&cache_path).expect("读取完成文件"), b"abcdefgh");
            assert!(!part_path.exists());
            server.join().expect("测试服务器线程");
        });
    });
}

fn spawn_416_then_full_server() -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("绑定测试端口");
    let address = listener.local_addr().expect("测试地址");
    let handle = thread::spawn(move || {
        for index in 0..2 {
            let mut stream = accept_with_timeout(&listener);
            let request = read_http_request(&mut stream);
            if index == 0 {
                assert!(
                    request.to_ascii_lowercase().contains("range: bytes=4-"),
                    "应发起 Range 续传请求，实际请求：{request}"
                );
                stream
                    .write_all(
                        b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .expect("写入 416 响应");
            } else {
                assert!(
                    !request.to_ascii_lowercase().contains("range:"),
                    "416 回退后应无 Range 重新下载完整文件，实际请求：{request}"
                );
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabcdefgh",
                    )
                    .expect("写入完整响应");
            }
        }
    });
    (format!("http://{address}/asset.bin"), handle)
}

#[test]
fn download_e2e_recovers_from_http_416_by_full_retry() {
    crate::local_smoke::with_local_smoke_test_env(true, || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("测试运行时");
        runtime.block_on(async {
            let temp = tempdir().expect("临时目录");
            let cache_path = temp.path().join("asset.bin");
            let part_path = crate::download::net::part_file_path(&cache_path);
            fs::write(&part_path, b"abcd").expect("写入旧 .part");
            let (url, server) = spawn_416_then_full_server();
            download_asset_to_file(
                DownloadFileRequest {
                    asset_url: &url,
                    cache_path: &cache_path,
                    expected_size: 8,
                    route: None,
                    candidate_urls: &[],
                    extra_hosts: &[],
                },
                None,
                |_| true,
            )
            .await
            .expect("416 后应清理分片并完整重下");
            assert_eq!(fs::read(&cache_path).expect("读取完成文件"), b"abcdefgh");
            assert!(!part_path.exists());
            server.join().expect("测试服务器线程");
        });
    });
}

#[test]
fn config_e2e_fault_injection_rolls_back_on_target_collision() {
    let temp = tempdir().expect("临时目录");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write_file(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"Profile\"\n",
    );
    write_file(
        &config_dir.join("qmclient/state/statistics.json"),
        "{\"time\":1}\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("qmclient", "故障注入")
        .expect("创建方案");
    // 当前配置写入了新值，同时把目标子目录替换成同名文件，使第二次写入必然失败。
    write_file(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"Current\"\n",
    );
    fs::remove_dir_all(config_dir.join("qmclient/state")).expect("移除状态目录");
    write_file(&config_dir.join("qmclient/state"), "blocker");
    let error = store
        .apply_with_options(&profile.id, false)
        .expect_err("目标子目录冲突必须触发失败");
    assert!(
        error.to_string().contains("应用配置方案"),
        "错误应标明应用失败：{error}"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/settings.cfg")).expect("读取回滚后的配置文件"),
        "player_name \"Current\"\n"
    );
    assert!(config_dir.join("qmclient/state").is_file());
}

#[test]
fn portable_tar_xz_extracts_launcher_and_rejects_traversal() {
    let temp = tempdir().expect("临时目录");
    let archive_path = temp.path().join("portable.tar.xz");
    let file = fs::File::create(&archive_path).expect("创建归档");
    let encoder = xz2::write::XzEncoder::new(file, 1);
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_size(3);
    header.set_mode(0o755);
    header.set_cksum();
    builder
        .append_data(&mut header, "ddnet-launcher", &b"exe"[..])
        .expect("写入 launcher");
    header.set_size(0);
    header.set_cksum();
    builder
        .append_data(&mut header, ".portable", &b""[..])
        .expect("写入 portable 标记");
    let encoder = builder.into_inner().expect("完成归档");
    encoder.finish().expect("完成 xz 流");
    let extract_root = temp.path().join("extract");
    let launcher = crate::app_update::extract_portable_archive(&archive_path, &extract_root)
        .expect("解压合法 tar.xz");
    assert_eq!(launcher, extract_root.join("ddnet-launcher"));
    assert_eq!(fs::read(&launcher).expect("读取解压结果"), b"exe");

    let bad_archive = temp.path().join("bad.tar.xz");
    let file = fs::File::create(&bad_archive).expect("创建恶意归档");
    let mut encoder = xz2::write::XzEncoder::new(file, 1);
    encoder
        .write_all(&raw_tar_entry("../escape.txt", b"evil"))
        .expect("写入路径穿越条目");
    encoder.finish().expect("完成恶意归档 xz 流");
    let error =
        crate::app_update::extract_portable_archive(&bad_archive, &temp.path().join("bad-extract"))
            .expect_err("路径穿越归档必须拒绝");
    assert!(error.to_string().contains("unsafe tar entry path"));
    assert!(!temp.path().join("escape.txt").exists());
}

fn raw_tar_entry(name: &str, data: &[u8]) -> Vec<u8> {
    let mut block = [0_u8; 512];
    let name_bytes = name.as_bytes();
    block[..name_bytes.len()].copy_from_slice(name_bytes);
    block[100..108].copy_from_slice(b"0000644\0");
    let size = format!("{:011o}\0", data.len());
    block[124..136].copy_from_slice(size.as_bytes());
    block[136..148].copy_from_slice(b"00000000000\0");
    block[148..156].copy_from_slice(b"        ");
    let checksum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
    let checksum_text = format!("{checksum:06o}\0 ");
    block[148..156].copy_from_slice(checksum_text.as_bytes());
    let mut output = block.to_vec();
    output.extend_from_slice(data);
    let padding = (512 - data.len() % 512) % 512;
    output.resize(output.len() + padding + 1024, 0);
    output
}
