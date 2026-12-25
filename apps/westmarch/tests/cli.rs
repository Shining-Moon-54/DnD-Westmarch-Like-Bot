//! Offline end-to-end checks; no Discord credentials or external network needed.
use axum::{response::Redirect, routing::get, Router};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::Duration,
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

/// Start the setup website and return the address shown to the operator.
fn start_setup_web(data: &Path, args: &[&str]) -> (ChildGuard, String) {
    let mut child = command(data)
        .arg("setup-web")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let child = ChildGuard(child);
    let url = lines
        .find_map(|line| {
            line.unwrap()
                .strip_prefix("Temporary setup / Temporäre Einrichtung: ")
                .map(str::to_owned)
        })
        .expect("web server exited");
    // Keep reading, otherwise the server could fail when printing.
    std::thread::spawn(move || lines.for_each(drop));
    (child, url)
}

fn free_port() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port().to_string()
}

#[test]
fn actual_setup_web_security_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(!cli(tmp.path(), &["setup-web", "--bind", "0.0.0.0"])
        .status
        .success());
    let (_server, url) = start_setup_web(tmp.path(), &["--port", &free_port()]);
    let addr: SocketAddr = url.strip_prefix("http://").unwrap().parse().unwrap();
    let response = request(
        addr,
        &format!("GET / HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"),
    );
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(response.to_lowercase().contains("cache-control: no-store"));
    assert!(response.contains("Discord-Bot-Token"));
    // With "no-referrer" browsers send "Origin: null" and the form cannot work.
    assert!(response
        .to_lowercase()
        .contains("referrer-policy: same-origin"));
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

#[test]
fn occupied_port_is_replaced_by_a_simple_one() {
    let tmp = tempfile::tempdir().unwrap();
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    let (_server, url) = start_setup_web(tmp.path(), &["--port", &port.to_string()]);
    let used: u16 = url.rsplit(':').next().unwrap().parse().unwrap();
    assert!([4040, 5050, 6060, 7070, 8080, 9090].contains(&used));
}

/// Self-signed certificate for 127.0.0.1, written to PEM files.
struct Certificate {
    cert: PathBuf,
    key: PathBuf,
    pem: String,
}

fn certificate(dir: &Path) -> Certificate {
    let generated = rcgen::generate_simple_self_signed(["127.0.0.1".to_owned()]).unwrap();
    let pem = generated.cert.pem();
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    std::fs::write(&cert, &pem).unwrap();
    std::fs::write(&key, generated.signing_key.serialize_pem()).unwrap();
    Certificate { cert, key, pem }
}

/// Browsers use HTTP/2 over TLS, which has no Host header.
#[tokio::test]
async fn setup_web_answers_http2_over_tls() {
    let tmp = tempfile::tempdir().unwrap();
    let tls = certificate(tmp.path());
    let (_server, url) = start_setup_web(
        &tmp.path().join("data"),
        &[
            "--bind",
            "127.0.0.1",
            "--port",
            &free_port(),
            "--tls-cert",
            tls.cert.to_str().unwrap(),
            "--tls-key",
            tls.key.to_str().unwrap(),
        ],
    );
    let client = reqwest::Client::builder()
        .no_proxy()
        .add_root_certificate(reqwest::Certificate::from_pem(tls.pem.as_bytes()).unwrap())
        .build()
        .unwrap();
    let page = client.get(&url).send().await.unwrap();
    assert_eq!(page.version(), reqwest::Version::HTTP_2);
    assert_eq!(page.status(), 200);

    let form = "code=wrong&bot_token=fake&guild_id=1&language=de&passphrase=test-passphrase&confirmation=test-passphrase";
    for (origin, expected) in [(url.as_str(), 401), ("https://attacker.invalid", 403)] {
        let response = client
            .post(&url)
            .header("origin", origin)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_follow_https_redirects_only() {
    let tmp = tempfile::tempdir().unwrap();
    let tls = certificate(tmp.path());
    let package = include_bytes!("../../../modules/packages/welcome.toml");
    let digest: String = Sha256::digest(package)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let app = Router::new()
        .route("/welcome.toml", get(|| async { package.as_slice() }))
        .route(
            "/release",
            get(|| async { Redirect::temporary("/welcome.toml") }),
        )
        .route("/loop", get(|| async { Redirect::temporary("/loop") }))
        .route(
            "/insecure",
            get(|| async { Redirect::temporary("http://127.0.0.1:1/welcome.toml") }),
        );
    let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(&tls.cert, &tls.key)
        .await
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("https://{}", listener.local_addr().unwrap());
    let server = axum_server::from_tcp_rustls(listener, config).unwrap();
    tokio::spawn(server.serve(app.into_make_service()));

    let download = |path: &str, sha256: &str| {
        command(tmp.path())
            .env("SSL_CERT_FILE", &tls.cert)
            .env("NO_PROXY", "127.0.0.1")
            .args(["module", "download", &format!("{base}{path}")])
            .args(["--sha256", sha256])
            .output()
            .unwrap()
            .status
            .success()
    };
    tokio::task::block_in_place(|| {
        assert!(!download("/insecure", &digest));
        assert!(!download("/loop", &digest));
        assert!(!download("/release", &"0".repeat(64)));
        assert!(ok(tmp.path(), &["module", "list"]).contains("No installed modules"));
        assert!(download("/release", &digest));
        assert!(ok(tmp.path(), &["module", "list"]).contains("welcome 0.1.0 disabled"));
    });
}

#[test]
fn doctor_distinguishes_setup_states() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("instance");
    let failure = |path: &Path| {
        let out = cli(path, &["doctor"]);
        assert!(!out.status.success());
        String::from_utf8(out.stderr).unwrap()
    };
    // A mistyped path is reported and not created.
    assert!(failure(&path).contains("not found"));
    assert!(!path.exists());

    ok(&path, &["init"]);
    assert!(ok(&path, &["doctor"]).contains("not configured yet"));

    let runtime = "schema_version = 1\nlanguage = \"de\"\nguild_id = 42\n";
    std::fs::write(path.join("runtime.toml"), runtime).unwrap();
    assert!(failure(&path).contains("interrupted"));

    std::fs::write(path.join("credentials.toml"), "garbage").unwrap();
    assert!(failure(&path).contains("Damaged"));

    // Structurally valid vault; doctor needs neither passphrase nor network.
    let vault = westmarch_core::vault::Vault::encrypt("synthetic", "test passphrase").unwrap();
    std::fs::write(
        path.join("credentials.toml"),
        toml::to_string(&vault).unwrap(),
    )
    .unwrap();
    assert!(ok(&path, &["doctor"]).contains("complete"));

    // A plaintext token left behind means that setup did not finish.
    let secret = "plaintext-token-value";
    std::fs::write(
        path.join("bootstrap.toml"),
        format!("bot_token = \"{secret}\"\n"),
    )
    .unwrap();
    let message = failure(&path);
    assert!(message.contains("interrupted") && !message.contains(secret));

    std::fs::write(path.join("bootstrap.toml"), "bot_token = ").unwrap();
    assert!(failure(&path).contains("Damaged"));
}
