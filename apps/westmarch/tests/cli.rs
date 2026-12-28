//! Offline end-to-end checks; no Discord credentials or external network needed.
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
    let foreign = [
        "module",
        "download",
        "https://example.com/welcome.toml",
        "--sha256",
        digest,
    ];
    let refused = cli(path, &foreign);
    assert!(String::from_utf8_lossy(&refused.stderr).contains("only be downloaded from GitHub"));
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

/// Start the setup website and return everything it shows to the operator.
fn start_and_read(data: &Path, args: &[&str]) -> (ChildGuard, Vec<String>) {
    let mut child = command(data)
        .arg("setup-web")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let child = ChildGuard(child);
    let mut shown = Vec::new();
    while !shown
        .last()
        .is_some_and(|line: &String| line.starts_with("Expires in"))
    {
        shown.push(lines.next().expect("web server exited").unwrap());
    }
    // Keep reading, otherwise the server could fail when printing.
    std::thread::spawn(move || lines.for_each(drop));
    (child, shown)
}

/// The value after a label in the output of the program.
fn shown_value(shown: &[String], label: &str) -> String {
    let value = shown.iter().find_map(|line| line.strip_prefix(label));
    value.expect(label).to_owned()
}

/// Start the setup website and return its address.
fn start_setup_web(data: &Path, args: &[&str]) -> (ChildGuard, String) {
    let (child, shown) = start_and_read(data, args);
    let url = shown_value(&shown, "Temporary setup / Temporäre Einrichtung: ");
    (child, url)
}

#[test]
fn public_addresses_are_refused_with_lan_access() {
    let tmp = tempfile::tempdir().unwrap();
    for address in ["0.0.0.0", "::", "8.8.8.8", "2001:db8::1"] {
        let refused = cli(tmp.path(), &["setup-web", "--lan", "--bind", address]);
        assert!(!refused.status.success(), "{address}");
        let message = String::from_utf8_lossy(&refused.stderr).into_owned();
        assert!(message.contains("Only loopback or a private LAN address"));
    }
}

#[test]
fn local_start_explains_access_from_the_home_network() {
    let tmp = tempfile::tempdir().unwrap();
    let port = free_port();
    let (_server, shown) = start_and_read(tmp.path(), &["--port", &port]);
    let shown = shown.join("\n");
    assert!(shown.contains("setup-web --lan"));
    assert!(shown.contains(&format!("ssh -L {port}:127.0.0.1:{port}")));
}

/// The certificate the server really uses is the one shown in the console.
#[tokio::test]
async fn lan_access_makes_its_own_certificate() {
    let tmp = tempfile::tempdir().unwrap();
    let args = ["--lan", "--bind", "127.0.0.1", "--port", &free_port()];
    let (_server, shown) = start_and_read(tmp.path(), &args);
    let url = shown_value(&shown, "Temporary setup / Temporäre Einrichtung: ");
    let fingerprint = shown_value(&shown, "Certificate / Zertifikat (SHA-256): ");
    assert!(url.starts_with("https://"));

    // The test compares the fingerprint, as a person does in the browser.
    let client = reqwest::Client::builder()
        .no_proxy()
        .danger_accept_invalid_certs(true)
        .tls_info(true)
        .build()
        .unwrap();
    let page = client.get(&url).send().await.unwrap();
    assert_eq!(page.status(), 200);
    let info = page.extensions().get::<reqwest::tls::TlsInfo>().unwrap();
    let digest = Sha256::digest(info.peer_certificate().unwrap());
    assert_eq!(
        fingerprint.replace(':', "").to_lowercase(),
        hex::encode(digest)
    );

    // Neither the certificate nor its key is written to the disk.
    let mut files: Vec<_> = std::fs::read_dir(tmp.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["bootstrap.toml", "setup.lock"]);
}

#[test]
fn plain_http_is_redirected_on_the_https_port() {
    let tmp = tempfile::tempdir().unwrap();
    let args = ["--lan", "--bind", "127.0.0.1", "--port", &free_port()];
    let (_server, url) = start_setup_web(tmp.path(), &args);
    let addr: SocketAddr = url.strip_prefix("https://").unwrap().parse().unwrap();

    // The target is our own address, whatever the request claims.
    for request_line in ["GET /", "GET //attacker.invalid/", "HEAD /"] {
        let raw = format!("{request_line} HTTP/1.1\r\nHost: attacker.invalid\r\n\r\n");
        let answer = request(addr, &raw);
        assert!(answer.starts_with("HTTP/1.1 307"), "{answer}");
        assert!(answer.contains(&format!("\r\nLocation: {url}/\r\n")));
        assert!(!answer.contains("attacker"));
        assert!(!answer.contains("<form"));
    }

    // Input is refused, not redirected, even if it is larger than one packet.
    let body = format!("code=wrong&bot_token={}", "x".repeat(20_000));
    let answer = request(addr, &format!("POST / HTTP/1.1\r\nHost: {addr}\r\nOrigin: {url}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}", body.len()));
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(!answer.contains("Location"));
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

#[test]
fn community_data_moves_to_another_instance() {
    let tmp = tempfile::tempdir().unwrap();
    let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
    ok(&old, &["init"]);
    ok(&new, &["init"]);
    let guild = westmarch_core::guild::Guild::open(&old.join("westmarch.redb")).unwrap();
    guild
        .set_language(westmarch_core::config::Language::En)
        .unwrap();
    // The bot must be stopped first; two programs must not use one database.
    let file = tmp.path().join("export.jsonl");
    let file = file.to_str().unwrap();
    assert!(!cli(&old, &["data", "export", file]).status.success());
    drop(guild);

    ok(&old, &["data", "export", file]);
    // Neither an older export nor existing data is overwritten.
    assert!(!cli(&old, &["data", "export", file]).status.success());
    ok(&new, &["data", "import", file]);
    assert!(!cli(&new, &["data", "import", file]).status.success());
    let guild = westmarch_core::guild::Guild::open(&new.join("westmarch.redb")).unwrap();
    assert_eq!(
        guild.settings().language,
        westmarch_core::config::Language::En
    );
}

/// From one device to another, with only the folder of the backups.
#[test]
fn a_backup_brings_back_a_complete_instance() {
    use westmarch_core::{config::Language, guild::Guild};
    let tmp = tempfile::tempdir().unwrap();
    let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
    let disk = tmp.path().join("disk");
    ok(&old, &["init"]);
    let change = |path: &Path, language| {
        let guild = Guild::open(&path.join("westmarch.redb")).unwrap();
        guild.set_language(language).unwrap();
    };
    let language = |path: &Path| {
        let guild = Guild::open(&path.join("westmarch.redb")).unwrap();
        guild.settings().language
    };
    change(&old, Language::En);
    std::fs::write(old.join("runtime.toml"), "synthetic").unwrap();
    let run = |path: &Path, args: &[&str]| {
        let mut command = command(path);
        let out = command.args(args).env("WESTMARCH_BACKUP_DIR", &disk);
        let out = out.output().unwrap();
        let text = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
        (out.status.success(), text)
    };
    // A disk that is not connected is not replaced by a new folder.
    assert!(!run(&old, &["data", "backup"]).0 && !disk.exists());
    std::fs::create_dir(&disk).unwrap();
    let (saved, text) = run(&old, &["data", "backup"]);
    assert!(saved, "{text}");
    let (_, list) = run(&old, &["data", "restore"]);
    let name = list.lines().last().unwrap();

    ok(&new, &["init"]);
    let (restored, text) = run(&new, &["data", "restore", name]);
    assert!(restored, "{text}");
    assert_eq!(language(&new), Language::En);
    assert!(new.join("runtime.toml").exists());

    // Going back keeps the configuration and saves the current state first.
    change(&old, Language::De);
    std::fs::write(old.join("runtime.toml"), "newer").unwrap();
    let folder = disk.join(name);
    let (restored, text) = run(&old, &["data", "restore", folder.to_str().unwrap()]);
    assert!(restored, "{text}");
    assert_eq!(language(&old), Language::En);
    let kept = std::fs::read_to_string(old.join("runtime.toml")).unwrap();
    assert_eq!(kept, "newer");
    let (_, list) = run(&old, &["data", "restore"]);
    let undo = list.lines().last().unwrap();
    assert!(undo != name && run(&old, &["data", "restore", undo]).0);
    assert_eq!(language(&old), Language::De);
    assert!(!run(&old, &["data", "restore", "2020-01-01_00-00-00"]).0);
}

/// A test must never work on the data or the backups of the real instance.
#[test]
fn a_test_copy_keeps_away_from_the_real_data() {
    let tmp = tempfile::tempdir().unwrap();
    let (path, disk) = (tmp.path().join("test"), tmp.path().join("disk"));
    ok(&path, &["init"]);
    std::fs::create_dir(&disk).unwrap();
    let config = "schema_version = 1\nlanguage = \"de\"\nguild_id = 43\ntest = true\n";
    std::fs::write(path.join("runtime.toml"), config).unwrap();
    drop(westmarch_core::guild::Guild::open(&path.join("westmarch.redb")).unwrap());
    let run = |args: &[&str]| {
        let mut command = command(&path);
        command.args(args).env("WESTMARCH_BACKUP_DIR", &disk);
        command.output().unwrap()
    };
    let moved = run(&["data", "to-postgres", "--existing"]);
    let text = String::from_utf8(moved.stderr).unwrap();
    assert!(text.contains("Testkopie"), "{text}");
    assert!(run(&["data", "backup"]).status.success());
    assert_eq!(std::fs::read_dir(&disk).unwrap().count(), 0);
}

/// The provider is tested first; without an answer nothing is saved.
#[test]
fn ai_provider_is_tested_and_saved() {
    use westmarch_core::vault::Vault;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    ok(path, &["init"]);
    let vault = Vault::encrypt("synthetic", "passphrase").unwrap();
    std::fs::write(
        path.join("credentials.toml"),
        toml::to_string(&vault).unwrap(),
    )
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let good = r#"{"choices":[{"finish_reason":"stop","message":{"content":"OK"}}]}"#;
        for (status, body) in [("401 No", r#"{"error":"very-secret"}"#), ("200 OK", good)] {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
            );
            reader.get_mut().write_all(answer.as_bytes()).unwrap();
        }
    });
    let run = |args: &[&str]| {
        let mut command = command(path);
        command.args(args);
        command.env("WESTMARCH_VAULT_PASSWORD", "passphrase");
        command.env("WESTMARCH_AI_KEY", "very-secret");
        let out = command.output().unwrap();
        let text = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
        assert!(!text.contains("very-secret"), "{text}");
        (out.status.success(), text)
    };
    let setup = ["ai", "setup", "--address", &address, "--model", "m"];
    let (saved, text) = run(&setup);
    assert!(
        !saved && text.contains("Nichts wurde gespeichert"),
        "{text}"
    );
    assert!(!path.join("ai.toml").exists());
    let (saved, text) = run(&setup);
    assert!(saved, "{text}");
    server.join().unwrap();
    let file = std::fs::read_to_string(path.join("ai.toml")).unwrap();
    assert!(!file.contains("very-secret") && !file.contains("127.0.0.1"));
    let report = String::from_utf8(cli(path, &["doctor"]).stdout).unwrap();
    assert!(report.contains("ai.toml"));
    assert!(run(&["ai", "remove"]).0 && !path.join("ai.toml").exists());
}

/// Run by `scripts/postgres_test.sh`, with an encrypted connection.
#[test]
#[ignore = "needs a PostgreSQL server"]
fn data_moves_to_a_server_and_back() {
    use westmarch_core::{config::Language, guild::Guild, vault::Vault};
    let address = std::env::var("WESTMARCH_TEST_POSTGRES").expect("see the script");
    let root = std::env::var("WESTMARCH_TEST_ROOT").expect("see the script");
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("bot");
    ok(&path, &["init"]);
    let vault = Vault::encrypt("synthetic", "passphrase").unwrap();
    let vault = toml::to_string(&vault).unwrap();
    std::fs::write(path.join("credentials.toml"), vault).unwrap();
    let file = path.join("westmarch.redb");
    let guild = Guild::open(&file).unwrap();
    guild.set_language(Language::En).unwrap();
    drop(guild);

    let run = |args: &[&str], root: Option<&str>| {
        let mut command = command(&path);
        command.args(args).env_remove("SSL_CERT_FILE");
        command.env("WESTMARCH_VAULT_PASSWORD", "passphrase");
        command.env("WESTMARCH_DATABASE_URL", &address);
        command.envs(root.map(|root| ("SSL_CERT_FILE", root)));
        let out = command.output().unwrap();
        let text = [out.stdout, out.stderr].concat();
        let text = String::from_utf8(text).unwrap();
        // Neither the password nor the address appears anywhere.
        assert!(
            !text.contains("secret") && !text.contains("54329"),
            "{text}"
        );
        (out.status.success(), text)
    };
    // The certificate of the server is unknown, so nothing is sent or changed.
    let (moved, text) = run(&["data", "to-postgres"], None);
    assert!(!moved && text.contains("not reachable"), "{text}");
    assert!(file.exists() && !path.join("database.toml").exists());

    let root = Some(root.as_str());
    let (moved, text) = run(&["data", "to-postgres"], root);
    assert!(moved, "{text}");
    assert!(!file.exists() && path.join("westmarch-old-1.redb").exists());
    let saved = std::fs::read_to_string(path.join("database.toml")).unwrap();
    assert!(!saved.contains("secret"));
    let report = cli(&path, &["doctor"]).stdout;
    assert!(String::from_utf8(report).unwrap().contains("PostgreSQL"));
    let export = tmp.path().join("export.jsonl");
    let (exported, text) = run(&["data", "export", export.to_str().unwrap()], root);
    assert!(exported, "{text}");
    assert!(!run(&["data", "to-postgres"], root).0);

    let (moved, text) = run(&["data", "to-file"], root);
    assert!(moved, "{text}");
    assert!(!path.join("database.toml").exists());
    let guild = Guild::open(&file).unwrap();
    assert_eq!(guild.settings().language, Language::En);
    drop(guild);
    // The data on the server is still there: never mixed, but used if wanted.
    assert!(!run(&["data", "to-postgres"], root).0);
    assert!(file.exists());
    let (moved, text) = run(&["data", "to-postgres", "--existing"], root);
    assert!(moved, "{text}");
}
