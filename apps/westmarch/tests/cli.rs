//! Offline end-to-end checks; no Discord credentials or external network needed.
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

fn command(path: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_westmarch"));
    cmd.arg("--data-dir").arg(path);
    cmd
}

fn cli(path: &Path, args: &[&str]) -> Output {
    command(path).args(args).output().unwrap()
}

fn ok(path: &Path, args: &[&str]) -> String {
    let out = cli(path, args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn cli_module_lifecycle() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    ok(path, &["init"]);
    assert!(path.join("bootstrap.toml").exists());
    assert!(ok(path, &["module", "list"]).contains("No installed modules"));
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages/welcome.toml");
    let hash_file = std::fs::read_to_string(package.with_extension("toml.sha256")).unwrap();
    let digest = hash_file.split_whitespace().next().unwrap();
    let package = package.to_str().unwrap();
    assert!(!cli(
        path,
        &["module", "install", package, "--sha256", &"0".repeat(64)]
    )
    .status
    .success());
    ok(path, &["module", "install", package, "--sha256", digest]);
    assert!(ok(path, &["module", "list"]).contains("welcome 0.1.0 disabled"));
    ok(path, &["module", "enable", "welcome"]);
    assert!(ok(path, &["module", "list"]).contains("welcome 0.1.0 enabled"));
    ok(path, &["module", "disable", "welcome"]);
    assert!(ok(path, &["doctor"]).contains("1 installed, 0 enabled"));
    let updated = tmp.path().join("welcome-update.toml");
    let bytes = std::fs::read_to_string(package)
        .unwrap()
        .replace("version = \"0.1.0\"", "version = \"0.2.0\"");
    std::fs::write(&updated, bytes).unwrap();
    let next_hash = "53bfe17ac073364b93adee1140823ec9fc2001b013e9ce123fc482a7ba95227d";
    let args = [
        "module",
        "update",
        "welcome",
        updated.to_str().unwrap(),
        "--sha256",
        next_hash,
    ];
    let insecure = [
        "module",
        "update-download",
        "welcome",
        "http://127.0.0.1:1/welcome.toml",
        "--sha256",
        next_hash,
    ];
    assert!(!cli(path, &insecure).status.success());
    assert!(ok(path, &["module", "list"]).contains("welcome 0.1.0 disabled"));
    ok(path, &args);
    assert!(ok(path, &["module", "list"]).contains("welcome 0.2.0 disabled"));
    assert!(!cli(path, &args).status.success());
    ok(path, &["module", "enable", "welcome"]);
    assert!(!cli(path, &["module", "remove", "welcome"]).status.success());
    ok(path, &["module", "disable", "welcome"]);
    let bootstrap = std::fs::read(path.join("bootstrap.toml")).unwrap();
    ok(path, &["module", "remove", "welcome"]);
    assert!(ok(path, &["doctor"]).contains("0 installed, 0 enabled"));
    let preserved = std::fs::read(path.join("bootstrap.toml")).unwrap();
    assert_eq!(preserved, bootstrap);
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn request(addr: SocketAddr, raw: &str) -> String {
    let mut tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    tcp.write_all(raw.as_bytes()).unwrap();
    let mut bytes = Vec::new();
    tcp.read_to_end(&mut bytes).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn actual_setup_web_security_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(!cli(tmp.path(), &["setup-web", "--bind", "0.0.0.0"])
        .status
        .success());
    let bound = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = bound.local_addr().unwrap();
    drop(bound);
    let mut child = ChildGuard(
        command(tmp.path())
            .args([
                "setup-web",
                "--bind",
                "127.0.0.1",
                "--port",
                &addr.port().to_string(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok() {
            break;
        }
        assert!(child.0.try_wait().unwrap().is_none(), "web server exited");
        assert!(Instant::now() < deadline, "web server did not start");
        thread::sleep(Duration::from_millis(50));
    }
    let response = request(
        addr,
        &format!("GET / HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"),
    );
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(response.to_lowercase().contains("cache-control: no-store"));
    assert!(response.contains("Discord-Bot-Token"));
    let forbidden = request(
        addr,
        "GET / HTTP/1.1\r\nHost: attacker.invalid\r\nConnection: close\r\n\r\n",
    );
    assert!(forbidden.starts_with("HTTP/1.1 403"));
    let body = "code=wrong&bot_token=fake&guild_id=1&language=de&passphrase=test-passphrase&confirmation=test-passphrase";
    let cross = request(addr, &format!("POST / HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://attacker.invalid\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()));
    assert!(cross.starts_with("HTTP/1.1 403"));
    let wrong = request(addr, &format!("POST / HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()));
    assert!(wrong.starts_with("HTTP/1.1 401"));
    assert!(!tmp.path().join("credentials.toml").exists());
    assert!(!tmp.path().join("runtime.toml").exists());
}
