//! Runs the real event loop against a small local imitation of Discord.
//! No internet connection, no real token.
use super::*;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use serde_json::{json, Value};
use tokio::sync::{mpsc, Mutex};
use westmarch_core::config::Paths;

const GUILD: u64 = 42;

/// Requests the bot sent, and interactions the test sends to the bot.
struct Mock {
    received: mpsc::UnboundedSender<(String, Value)>,
    interactions: Mutex<mpsc::UnboundedReceiver<Value>>,
}

async fn gateway(mut socket: WebSocket, mock: Arc<Mock>) {
    let hello = json!({"op": 10, "d": {"heartbeat_interval": 45_000}, "s": null, "t": null});
    socket.send(hello.to_string().into()).await.unwrap();
    // The first message is the identification of the bot.
    let identify = loop {
        match socket.recv().await.unwrap().unwrap() {
            Message::Text(text) => {
                let value: Value = serde_json::from_str(&text).unwrap();
                if value["op"] == 2 {
                    break value;
                }
            }
            Message::Binary(_) => panic!("unexpected binary message"),
            _ => {}
        }
    };
    mock.received
        .send(("identify".into(), identify["d"]["intents"].clone()))
        .unwrap();
    let ready = json!({"op": 0, "s": 1, "t": "READY", "d": {
        "v": 10, "application": {"id": "7", "flags": 0}, "guilds": [], "session_id": "s",
        "resume_gateway_url": "ws://127.0.0.1:1", "shard": [0, 1], "user": user(),
    }});
    socket.send(ready.to_string().into()).await.unwrap();
    let mut interactions = mock.interactions.lock().await;
    let mut sequence = 1;
    loop {
        tokio::select! {
            data = interactions.recv() => {
                let Some(data) = data else { return };
                sequence += 1;
                let event = json!({"op": 0, "s": sequence, "t": "INTERACTION_CREATE", "d": data});
                socket.send(event.to_string().into()).await.unwrap();
            }
            message = socket.recv() => match message {
                Some(Ok(Message::Close(_))) => {
                    mock.received.send(("closed".into(), Value::Null)).unwrap();
                    // Reading on sends the close confirmation.
                    while socket.recv().await.is_some() {}
                    return;
                }
                Some(Ok(_)) => {}
                _ => return,
            }
        }
    }
}

fn user() -> Value {
    json!({"id": "7", "username": "Testbot", "discriminator": "0", "avatar": null,
        "bot": true, "mfa_enabled": false, "verified": true, "email": null, "flags": 0})
}

fn interaction(kind: u8, admin: bool, data: Value) -> Value {
    let permissions = if admin { "8" } else { "0" };
    json!({
        "id": "100", "application_id": "7", "type": kind, "token": "answer", "version": 1,
        "guild_id": GUILD.to_string(), "channel_id": "5", "locale": "de", "entitlements": [],
        "authorizing_integration_owners": {}, "attachment_size_limit": 1000,
        "member": {"user": user(), "roles": [], "joined_at": "2026-01-01T00:00:00+00:00",
            "deaf": false, "mute": false, "flags": 0, "permissions": permissions},
        "data": data,
    })
}

fn module_command(kind: u8, admin: bool, action: &str, id: &str) -> Value {
    let id = json!({"name": "id", "type": 3, "value": id, "focused": kind == 4});
    interaction(
        kind,
        admin,
        json!({"id": "9", "name": "wm-module", "type": 1, "options": [
            {"name": "action", "type": 3, "value": action}, id,
        ]}),
    )
}

fn component(custom_id: &str, kind: u8, values: &[&str]) -> Value {
    let mut value = interaction(
        3,
        false,
        json!({"custom_id": custom_id, "component_type": kind, "values": values}),
    );
    value["message"] = json!({
        "id": "8", "channel_id": "5", "author": user(), "content": "", "type": 0,
        "timestamp": "2026-01-01T00:00:00+00:00", "edited_timestamp": null, "tts": false,
        "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "pinned": false,
    });
    value
}

type Received = mpsc::UnboundedReceiver<(String, Value)>;

async fn next(received: &mut Received) -> (String, Value) {
    tokio::time::timeout(Duration::from_secs(10), received.recv())
        .await
        .expect("the bot did not react in time")
        .unwrap()
}

/// Start the imitation and return its address without a scheme.
async fn start_mock(mock: Arc<Mock>) -> String {
    async fn callback(State(mock): State<Arc<Mock>>, Json(body): Json<Value>) -> StatusCode {
        mock.received.send(("answer".into(), body)).unwrap();
        StatusCode::NO_CONTENT
    }
    async fn register(State(mock): State<Arc<Mock>>, Json(body): Json<Value>) -> Json<Value> {
        mock.received.send(("commands".into(), body)).unwrap();
        Json(json!([]))
    }
    async fn guild(Path(id): Path<String>) -> Result<Json<Value>, StatusCode> {
        if id != GUILD.to_string() {
            return Err(StatusCode::NOT_FOUND);
        }
        Ok(Json(json!({
            "id": id, "name": "Testserver", "owner_id": "1", "afk_timeout": 60, "emojis": [],
            "default_message_notifications": 0, "explicit_content_filter": 0, "features": [],
            "mfa_level": 0, "nsfw_level": 0, "preferred_locale": "de", "roles": [],
            "premium_progress_bar_enabled": false, "system_channel_flags": 0,
            "verification_level": 0,
        })))
    }
    let application = json!({"id": "7", "name": "Test", "description": "", "icon": null,
        "bot_public": false, "bot_require_code_grant": false, "verify_key": "", "team": null});
    let app = Router::new()
        .route("/api/v10/users/@me", get(|| async { Json(user()) }))
        .route(
            "/api/v10/applications/@me",
            get(|| async { Json(application) }),
        )
        .route("/api/v10/guilds/{id}", get(guild))
        .route("/api/v10/applications/7/guilds/42/commands", put(register))
        .route("/api/v10/interactions/100/answer/callback", post(callback))
        .fallback(get(
            |State(mock): State<Arc<Mock>>, upgrade: WebSocketUpgrade| async move {
                upgrade.on_upgrade(move |socket| gateway(socket, mock))
            },
        ))
        .with_state(mock);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr.to_string()
}

fn install_module(store: &ModuleStore) {
    use sha2::{Digest, Sha256};
    let raw = include_bytes!("../../../../modules/packages/welcome.toml");
    let digest: String = Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    store.install(raw, &digest).unwrap();
}

#[tokio::test]
async fn bot_registers_answers_and_stops_cleanly() {
    crate::install_crypto_provider();
    let dir = tempfile::tempdir().unwrap();
    let modules = ModuleStore::new(Paths::new(dir.path()));
    install_module(&modules);

    let (sender, mut received) = mpsc::unbounded_channel();
    let (send_interaction, interactions) = mpsc::unbounded_channel();
    let mock = Arc::new(Mock {
        received: sender,
        interactions: Mutex::new(interactions),
    });
    let addr = start_mock(mock).await;

    let client = Client::builder()
        .token("synthetic".into())
        .proxy(addr.clone(), true)
        .build();
    let guild = Id::new(GUILD);
    let (application, name) = verify_with(&client, guild).await.unwrap();
    assert_eq!(name, "Testserver");
    let foreign = verify_with(&client, Id::new(43)).await.unwrap_err();
    assert!(foreign.to_string().contains("client_id=7"));

    let config = ConfigBuilder::new("synthetic".into(), Intents::empty())
        .proxy_url(format!("ws://{addr}"))
        .build();
    let bot = Arc::new(Bot {
        client,
        application,
        guild,
        panel: Panel {
            lang: Language::De,
            modules: modules.clone(),
        },
    });
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(serve(
        bot,
        Shard::with_config(ShardId::ONE, config),
        async move {
            let _ = stopped.await;
        },
    ));

    assert_eq!(next(&mut received).await, ("identify".into(), json!(0)));
    let (kind, commands) = next(&mut received).await;
    assert_eq!(kind, "commands");
    assert_eq!(commands[0]["name"], "westmarch");
    assert_eq!(commands[1]["options"][1]["autocomplete"], true);

    // Send one interaction and return the data of the answer.
    let mut ask = async |value: Value| -> Value {
        send_interaction.send(value).unwrap();
        let (kind, mut body) = next(&mut received).await;
        assert_eq!(kind, "answer");
        let data = body["data"].take();
        if body["type"] == 4 {
            assert_eq!(data["flags"], 64, "answers must be private");
            assert_eq!(data["allowed_mentions"]["parse"], json!([]));
        }
        data
    };
    let text = |data: &Value| data["content"].as_str().unwrap().to_owned();

    let home = json!({"id": "9", "name": "westmarch", "type": 1});
    let home = ask(interaction(2, false, home)).await;
    assert!(text(&home).contains(westmarch_core::ORIGINAL));
    assert_eq!(
        home["components"][0]["components"][0]["custom_id"],
        "westmarch:modules"
    );

    // Disabled modules are invisible to players and cannot be enabled by them.
    let list = ask(component("westmarch:modules", 2, &[])).await;
    assert!(!text(&list).contains("welcome"));
    assert_eq!(list["components"], json!([]));
    let denied = ask(module_command(2, false, "enable", "welcome")).await;
    assert!(text(&denied).contains("Nur Administratoren"));
    assert!(!modules.get("welcome").unwrap().unwrap().enabled);
    let hidden = ask(module_command(4, false, "enable", "")).await;
    assert_eq!(hidden["choices"], json!([]));

    // An administrator gets the module suggested and enables it.
    let suggested = ask(module_command(4, true, "enable", "WILL")).await;
    assert_eq!(suggested["choices"][0]["value"], "welcome");
    ask(module_command(2, true, "enable", "welcome")).await;
    assert!(modules.get("welcome").unwrap().unwrap().enabled);

    // Now every player can pick it from the menu.
    let list = ask(component("westmarch:modules", 2, &[])).await;
    let menu = &list["components"][0]["components"][0];
    assert_eq!(menu["options"][0]["value"], "welcome");
    let opened = ask(component("westmarch:open", 3, &["welcome"])).await;
    assert!(text(&opened).starts_with("**Willkommen**"));

    // Interactions from another server are ignored: the next answer belongs to
    // the following request.
    let mut foreign = module_command(2, true, "disable", "welcome");
    foreign["guild_id"] = json!("43");
    send_interaction.send(foreign).unwrap();
    let missing = ask(module_command(2, false, "open", "unknown")).await;
    assert!(text(&missing).contains("nicht verfügbar"));
    assert!(modules.get("welcome").unwrap().unwrap().enabled);

    stop.send(()).unwrap();
    assert_eq!(next(&mut received).await.0, "closed");
    // Waiting for the shutdown timeout would mean the close was not noticed.
    let ended = tokio::time::timeout(Duration::from_secs(2), running).await;
    ended.expect("slow shutdown").unwrap().unwrap();
}
