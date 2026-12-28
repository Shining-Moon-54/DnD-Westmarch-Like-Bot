//! Runs the real event loop against a small local imitation of Discord.
//! No internet connection, no real token.
use super::{
    ui::{Input, Purpose},
    *,
};
use crate::{ai::Provider, web::InternetState};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::StatusCode,
    routing::{get, patch, post, put},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{mpsc, Mutex};
use westmarch_core::{
    backups::Backups,
    characters::Sheet,
    config::{Language, Paths},
    economy::{Good, Owner},
    guild::{Actor, Guild},
    modules::ModuleStore,
    programs::{Programs, Request},
    settings::{Feature, Settings},
};

const GUILD: u64 = 42;

/// Requests the bot sent, and interactions the test sends to the bot.
struct Mock {
    received: mpsc::UnboundedSender<(String, Value)>,
    interactions: Mutex<mpsc::UnboundedReceiver<Value>>,
    /// Thread 900 is archived until the bot opens it.
    is_archived: AtomicBool,
    /// Answers to interactions get lost while this is set.
    loses_answers: Arc<AtomicBool>,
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
    value["message"] = sent_message();
    value
}

fn sent_message() -> Value {
    json!({
        "id": "8", "channel_id": "5", "author": user(), "content": "", "type": 0,
        "timestamp": "2026-01-01T00:00:00+00:00", "edited_timestamp": null, "tts": false,
        "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "pinned": false,
    })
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
    /// Answers with files are multipart; their JSON is the first value.
    fn first_json(body: &[u8]) -> Value {
        let start = body.iter().position(|b| *b == b'{').unwrap();
        let mut values = serde_json::Deserializer::from_slice(&body[start..]).into_iter();
        values.next().unwrap().unwrap()
    }
    async fn callback(State(mock): State<Arc<Mock>>, body: axum::body::Bytes) -> StatusCode {
        if mock.loses_answers.swap(false, Ordering::SeqCst) {
            mock.received.send(("answer".into(), json!({}))).unwrap();
            return StatusCode::INTERNAL_SERVER_ERROR;
        }
        let body = first_json(&body);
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
    async fn channels() -> Json<Value> {
        Json(json!([
            {"id": "79", "type": 15, "name": "regeln", "position": 2},
            {"id": "78", "type": 2, "name": "Sprache", "position": 1},
            {"id": "77", "type": 0, "name": "quests", "position": 0},
        ]))
    }
    /// Everyone except number 404 is on the server.
    async fn member(
        Path((_, id)): Path<(String, String)>,
    ) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
        if id == "404" {
            let error = json!({"code": 10007, "message": "Unknown Member"});
            return Err((StatusCode::NOT_FOUND, Json(error)));
        }
        let mut member = interaction(2, false, Value::Null)["member"].take();
        member["user"]["id"] = json!(id);
        member["nick"] = json!(format!("Person {id}"));
        Ok(Json(member))
    }
    /// Everything the bot posts by itself. User 6 blocks private messages.
    async fn private_channel(Json(body): Json<Value>) -> Json<Value> {
        let user = body["recipient_id"].as_u64();
        let user = user.unwrap_or_else(|| body["recipient_id"].as_str().unwrap().parse().unwrap());
        Json(json!({"id": (1000 + user).to_string(), "type": 1}))
    }
    async fn message(
        State(mock): State<Arc<Mock>>,
        Path(channel): Path<String>,
        Json(body): Json<Value>,
    ) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
        if channel == "1066" {
            let error = json!({"code": 0, "message": "500: Internal Server Error"});
            return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(error)));
        }
        if channel == "1006" {
            let error = json!({"code": 50007, "message": "Cannot send messages to this user"});
            return Err((StatusCode::FORBIDDEN, Json(error)));
        }
        mock.received
            .send((format!("post {channel}"), body))
            .unwrap();
        Ok(Json(sent_message()))
    }
    /// The page that follows after Discord was asked to wait.
    async fn replaced(State(mock): State<Arc<Mock>>, body: axum::body::Bytes) -> Json<Value> {
        let body = first_json(&body);
        mock.received.send(("replaced".into(), body)).unwrap();
        Json(sent_message())
    }
    async fn edited(
        State(mock): State<Arc<Mock>>,
        Path((channel, _)): Path<(String, String)>,
        Json(body): Json<Value>,
    ) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
        if channel == "900" && mock.is_archived.load(Ordering::SeqCst) {
            let error = json!({"code": 50083, "message": "Thread is archived"});
            return Err((StatusCode::BAD_REQUEST, Json(error)));
        }
        mock.received
            .send((format!("edit {channel}"), body))
            .unwrap();
        Ok(Json(sent_message()))
    }
    async fn thread(
        State(mock): State<Arc<Mock>>,
        Path(channel): Path<String>,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        assert_eq!(body["archived"], false);
        mock.is_archived.store(false, Ordering::SeqCst);
        mock.received
            .send((format!("thread {channel}"), body))
            .unwrap();
        Json(json!({"id": channel, "type": 11}))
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
        .route("/api/v10/guilds/{id}/members/{user}", get(member))
        .route("/api/v10/guilds/{id}/channels", get(channels))
        .route("/api/v10/applications/7/guilds/42/commands", put(register))
        .route("/api/v10/interactions/100/answer/callback", post(callback))
        .route(
            "/api/v10/webhooks/7/answer/messages/@original",
            patch(replaced),
        )
        .route("/api/v10/users/@me/channels", post(private_channel))
        .route("/api/v10/channels/{channel}", patch(thread))
        .route("/api/v10/channels/{channel}/messages", post(message))
        .route("/api/v10/channels/{channel}/messages/{id}", patch(edited))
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

fn install_module(store: &ModuleStore, raw: &[u8]) {
    use sha2::{Digest, Sha256};
    let digest: String = Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    store.install(raw, &digest).unwrap();
}

/// A running bot connected to the imitation.
struct Session {
    received: Received,
    interactions: mpsc::UnboundedSender<Value>,
    /// Posts and private messages seen while waiting for answers.
    posts: Vec<(String, Value)>,
    stop: tokio::sync::oneshot::Sender<()>,
    running: tokio::task::JoinHandle<Result<()>>,
    modules: ModuleStore,
    dir: tempfile::TempDir,
    bot: Arc<Bot>,
    loses_answers: Arc<AtomicBool>,
}

impl Session {
    async fn start() -> Self {
        Self::start_with(None).await
    }

    async fn start_with(ai: Option<Provider>) -> Self {
        crate::install_crypto_provider();
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let modules = ModuleStore::new(paths.clone());
        let welcome = include_bytes!("../../../../modules/packages/welcome.toml");
        install_module(&modules, welcome);

        let (sender, mut received) = mpsc::unbounded_channel();
        let (send_interaction, interactions) = mpsc::unbounded_channel();
        let loses_answers = Arc::new(AtomicBool::new(false));
        let mock = Arc::new(Mock {
            received: sender,
            interactions: Mutex::new(interactions),
            is_archived: AtomicBool::new(true),
            loses_answers: Arc::clone(&loses_answers),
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
                community: Arc::new(Guild::open(&paths.database()).unwrap()),
                programs: Programs::new(paths.clone()).unwrap(),
                logins: crate::web::Logins::default(),
                ai,
                plans: Default::default(),
                backups: Backups::new(paths.clone(), None),
                new_version: Default::default(),
            },
            changed: Notify::new(),
            members: members::Members::default(),
        });
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let shard = Shard::with_config(ShardId::ONE, config);
        let running = tokio::spawn(serve(Arc::clone(&bot), shard, async move {
            let _ = stopped.await;
        }));

        assert_eq!(next(&mut received).await, ("identify".into(), json!(0)));
        let (kind, commands) = next(&mut received).await;
        assert_eq!(kind, "commands");
        assert_eq!(commands[0]["name"], "westmarch");
        assert_eq!(commands[1]["options"][1]["autocomplete"], true);
        Self {
            received,
            interactions: send_interaction,
            posts: Vec::new(),
            stop,
            running,
            modules,
            dir,
            bot,
            loses_answers,
        }
    }

    fn send(&self, interaction: Value) {
        self.interactions.send(interaction).unwrap();
    }

    /// Send one interaction and return the data of the answer.
    async fn ask(&mut self, interaction: Value) -> Value {
        self.send(interaction);
        loop {
            let (kind, mut body) = next(&mut self.received).await;
            if kind != "answer" {
                self.posts.push((kind, body));
                continue;
            }
            let data = body["data"].take();
            if body["type"] == 4 || body["type"] == 7 {
                assert_eq!(data["flags"], 64, "answers must be private");
                assert_eq!(data["allowed_mentions"]["parse"], json!([]));
            }
            return data;
        }
    }

    /// Wait for a post or private message containing the text.
    async fn expect_post(&mut self, kind: &str, text: &str) -> Value {
        loop {
            let found = self.posts.iter().position(|(k, body)| {
                k == kind && body["content"].as_str().is_some_and(|c| c.contains(text))
            });
            if let Some(position) = found {
                return self.posts.remove(position).1;
            }
            let post = next(&mut self.received).await;
            self.posts.push(post);
        }
    }

    /// Put an image into the folder for new maps.
    fn offer_map(&self, name: &str, width: u32, height: u32) {
        let folder = Paths::new(self.dir.path()).maps().join("import");
        std::fs::create_dir_all(&folder).unwrap();
        let file = std::fs::File::create(folder.join(name)).unwrap();
        let mut writer = png::Encoder::new(file, width, height)
            .write_header()
            .unwrap();
        writer
            .write_image_data(&vec![200; (width * height) as usize])
            .unwrap();
    }

    async fn stop(mut self) {
        self.stop.send(()).unwrap();
        while next(&mut self.received).await.0 != "closed" {}
        // Waiting for the shutdown timeout would mean the close was not noticed.
        let ended = tokio::time::timeout(Duration::from_secs(2), self.running).await;
        ended.expect("slow shutdown").unwrap().unwrap();
    }
}

fn text(data: &Value) -> String {
    data["content"].as_str().unwrap().to_owned()
}

/// Act as a certain user.
fn as_user(id: u64, mut interaction: Value) -> Value {
    interaction["member"]["user"]["id"] = json!(id.to_string());
    interaction["member"]["permissions"] = json!(if id == 1 { "8" } else { "0" });
    interaction
}

fn click(user: u64, id: &str) -> Value {
    as_user(user, component(id, 2, &[]))
}

/// Submit a form. Values starting with `=` are menu choices, `@` people.
fn submit(user: u64, id: &str, fields: &[(&str, &str)]) -> Value {
    let fields: Vec<Value> = fields
        .iter()
        .map(|(id, value)| {
            let choice =
                |kind: u8| json!({"type": kind, "id": 2, "custom_id": id, "values": [&value[1..]]});
            let component = match value.chars().next() {
                Some('=') => choice(3),
                Some('@') => choice(5),
                _ => json!({"type": 4, "id": 2, "custom_id": id, "value": value}),
            };
            json!({"type": 18, "id": 1, "component": component})
        })
        .collect();
    let mut form = component(id, 2, &[]);
    form["type"] = json!(5);
    form["data"] = json!({"custom_id": id, "components": fields});
    // The form was opened from a private page.
    form["message"]["flags"] = json!(64);
    as_user(user, form)
}

/// From an empty server to a paid reward, only with Discord interactions.
#[tokio::test]
async fn community_works_completely_in_discord() {
    let mut bot = Session::start().await;
    // Optional features are off; players cannot change that.
    let off = bot.ask(click(5, "wm:w:list:0")).await;
    assert!(text(&off).contains("ausgeschaltet"));
    let denied = component("wm:s:features:0", 3, &["maps"]);
    let denied = bot.ask(as_user(5, denied)).await;
    assert!(text(&denied).contains("nur Administratoren"));
    bot.ask(as_user(1, component("wm:s:channel:0", 8, &["77"])))
        .await;
    let rewards = [
        ("player-quest", "5"),
        ("player-hour", "2"),
        ("dm-quest", "1"),
        ("dm-hour", "0"),
        ("percent", "hard=200"),
    ];
    bot.ask(submit(1, "wm:s:rewards:0", &rewards)).await;
    let levels = [("max", "20"), ("base", "10"), ("step", "5"), ("table", "")];
    let table = bot.ask(submit(1, "wm:s:levels:0", &levels)).await;
    assert!(text(&table).contains("2 → 3: 15 XP"));

    // Two players register a character, the administrator approves them.
    let form = bot.ask(click(5, "wm:c:new:0")).await;
    assert_eq!(form["custom_id"], "wm:c:create:0");
    let sheet = [
        ("name", "Mira @everyone"),
        ("classes", "Magier 1"),
        ("level", "1"),
    ];
    for (user, id) in [(5, 1), (6, 2)] {
        bot.ask(submit(user, "wm:c:create:0", &sheet)).await;
        let foreign = bot.ask(click(9, &format!("wm:c:show:{id}"))).await;
        assert!(text(&foreign).contains("keinen solchen"));
        bot.ask(click(1, &format!("wm:m:approve:{id}"))).await;
    }
    bot.expect_post("post 1005", "freigegeben").await;
    // User 6 blocks private messages and finds the text in the menu once.
    let home = || {
        let command = json!({"id": "9", "name": "westmarch", "type": 1});
        as_user(6, interaction(2, false, command))
    };
    let mut tries = 0;
    while !text(&bot.ask(home()).await).contains("freigegeben") {
        tries += 1;
        assert!(tries < 100, "the message never reached the inbox");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!text(&bot.ask(home()).await).contains("freigegeben"));

    // The administrator offers a quest.
    let quest = [
        ("title", "Drachenhort"),
        ("description", "Ein Drache."),
        ("start", "31.12.2099 19:30"),
        ("hours", "2,5"),
        ("players", "1-4"),
    ];
    let wrong = bot
        .ask(submit(
            1,
            "wm:q:create:0",
            &[("title", "X"), ("start", "bald")],
        ))
        .await;
    assert!(text(&wrong).contains("31.01.2027"));
    bot.ask(submit(1, "wm:q:create:0", &quest)).await;
    let more = [
        ("levels", ""),
        ("difficulty", "=hard"),
        ("hidden", "Verrat"),
    ];
    bot.ask(submit(1, "wm:q:save-more:1", &more)).await;
    bot.ask(click(1, "wm:q:publish:1")).await;
    let post = bot.expect_post("post 77", "Drachenhort").await;
    assert!(!text(&post).contains("Verrat"));
    assert_eq!(post["allowed_mentions"]["parse"], json!([]));
    let hidden = bot.ask(click(5, "wm:q:hidden:1")).await;
    assert!(text(&hidden).contains("||Verrat||"));

    // A player applies, is chosen, plays and gets the reward.
    let form = bot.ask(click(5, "wm:q:apply:1")).await;
    let characters = &form["components"][0]["component"]["options"];
    assert_eq!(characters[0]["value"], "1");
    let application = [("character", "=1"), ("note", "keine Spinnen")];
    bot.ask(submit(5, "wm:q:applied:1", &application)).await;
    let players = bot.ask(click(1, "wm:q:players:1")).await;
    assert!(text(&players).contains("keine Spinnen"));
    let spying = bot.ask(click(6, "wm:q:players:1")).await;
    assert!(text(&spying).contains("nur der DM"));
    bot.ask(as_user(1, component("wm:q:select:1", 3, &["5"])))
        .await;
    bot.expect_post("post 1005", "dabei").await;
    let post = bot.expect_post("edit 77", "<@5>").await;
    assert!(!text(&post).contains("Spinnen"));
    bot.ask(click(1, "wm:q:start:1")).await;
    // The DM learns who is coming, here a character without a link.
    let links = bot.expect_post("post 1001", "Charaktere für").await;
    assert!(text(&links).contains("von Hand angelegt"), "{links}");
    let result = [("hours", "2,5"), ("present", "=5")];
    let done = bot.ask(submit(1, "wm:q:finished:1", &result)).await;
    // (5 + 2.5 h * 2) * 200 %
    assert!(text(&done).contains("20 XP"));
    bot.expect_post("edit 77", "Abgeschlossen").await;

    // Level-up only through the player.
    let hero = bot.ask(click(5, "wm:c:show:1")).await;
    assert!(text(&hero).contains("Level 1") && text(&hero).contains("20/10 XP"));
    bot.ask(click(5, "wm:c:level:1")).await;
    bot.ask(click(5, "wm:c:level-start:1")).await;
    let hero = bot.ask(click(5, "wm:c:level-finish:1")).await;
    assert!(text(&hero).contains("Level 2") && text(&hero).contains("10/15 XP"));

    // Rules become visible with their publication.
    let rule = [
        ("category", "Kampf"),
        ("title", "Flankieren"),
        ("body", "Vorteil"),
    ];
    bot.ask(submit(1, "wm:r:save:0", &rule)).await;
    let rules = bot.ask(click(5, "wm:r:list:0")).await;
    assert!(!text(&rules).contains("Flankieren"));
    bot.ask(click(1, "wm:r:publish:1")).await;
    let found = bot
        .ask(submit(5, "wm:r:search:0", &[("search", "vort")]))
        .await;
    assert!(text(&found).contains("Flankieren"));
    bot.stop().await;
}

/// Currencies, shop and campaigns, only with Discord interactions.
#[tokio::test]
async fn economy_and_campaigns_work_in_discord() {
    let mut bot = Session::start().await;
    let home = json!({"id": "9", "name": "westmarch", "type": 1});
    let menu = bot.ask(as_user(1, interaction(2, false, home))).await;
    assert!(!menu.to_string().contains("wm:b:list"));
    let off = bot.ask(click(5, "wm:b:list:0")).await;
    assert!(text(&off).contains("ausgeschaltet"));
    let all = Feature::OPTIONAL.map(Feature::id);
    bot.ask(as_user(1, component("wm:s:features:0", 3, &all)))
        .await;
    let sheet = [("name", "Mira"), ("classes", "Magier 4"), ("level", "4")];
    bot.ask(submit(5, "wm:c:create:0", &sheet)).await;
    bot.ask(click(1, "wm:m:approve:1")).await;

    // The administrator creates two currencies and an exchange.
    let denied = bot.ask(click(5, "wm:e:new-currency:0")).await;
    assert!(text(&denied).contains("nur Administratoren"));
    for (name, scope) in [("Ruhm", "=account"), ("Gold", "=character")] {
        let currency = [
            ("name", name),
            ("symbol", name),
            ("scope", scope),
            ("decimals", "2"),
        ];
        bot.ask(submit(1, "wm:e:save-currency:0", &currency)).await;
    }
    let rule = [("from", "=1"), ("give", "1"), ("to", "=2"), ("get", "2,5")];
    let page = bot.ask(submit(1, "wm:e:create-rule:0", &rule)).await;
    assert!(text(&page).contains("1 Ruhm → 2.5 Gold"), "{page}");
    let correction = [("good", "ruhm"), ("amount", "10"), ("note", "Fest")];
    let booked = bot.ask(submit(1, "wm:e:correct:1", &correction)).await;
    assert_eq!(text(&booked), "Gebucht.");

    // The player sees the price first, and a second click changes nothing.
    let form = component("wm:e:ask-exchange:0", 3, &["1"]);
    let form = bot.ask(as_user(5, form)).await;
    assert_eq!(form["custom_id"], "wm:e:quote:1");
    let order = [("character", "=1"), ("count", "4")];
    let preview = bot.ask(submit(5, "wm:e:quote:1", &order)).await;
    assert!(text(&preview).contains("10 Gold für Mira"), "{preview}");
    let confirm = &preview["components"][0]["components"][0]["custom_id"];
    let confirm = confirm.as_str().unwrap().to_owned();
    let account = bot.ask(click(5, &confirm)).await;
    assert!(text(&account).contains("Ruhm: 6 Ruhm"), "{account}");
    let again = bot.ask(click(5, &confirm)).await;
    assert!(text(&again).contains("inzwischen geändert"));

    // A moderator offers an item, the player buys and uses it.
    let denied = bot.ask(click(5, "wm:b:items:0")).await;
    assert!(text(&denied).contains("Dafür fehlt dir"));
    let list = [("lines", "Heiltrank | Trank\nSeil")];
    let imported = bot.ask(submit(1, "wm:b:import:0", &list)).await;
    assert!(text(&imported).contains("2 hinzugefügt"));
    let offer = [("currency", "=2"), ("price", "4,5"), ("stock", "3")];
    bot.ask(submit(1, "wm:b:create-offer:1", &offer)).await;
    let shop = bot.ask(click(5, "wm:b:list:0")).await;
    assert!(text(&shop).contains("Heiltrank · 4.5 Gold · noch 3"));
    let order = [("character", "=1"), ("count", "3")];
    let preview = bot.ask(submit(5, "wm:b:quote:1", &order)).await;
    assert!(preview.to_string().contains("Guthaben reicht nicht"));
    let order = [("character", "=1"), ("count", "2")];
    let preview = bot.ask(submit(5, "wm:b:quote:1", &order)).await;
    let confirm = &preview["components"][0]["components"][0]["custom_id"];
    let confirm = confirm.as_str().unwrap().to_owned();
    assert!(text(&bot.ask(click(5, &confirm)).await).contains("Gekauft"));
    let hero = bot.ask(click(5, "wm:c:show:1")).await;
    assert!(text(&hero).contains("2 × Heiltrank") && text(&hero).contains("Gold: 1 Gold"));
    let used = bot.ask(submit(5, "wm:b:use:1:1", &[("count", "1")])).await;
    assert!(text(&used).contains("1 × Heiltrank"));

    // A quest belongs to a campaign; secrets stay with the DMs.
    let campaign = [("title", "Winterkrieg"), ("summary", "Im Norden")];
    bot.ask(submit(1, "wm:k:save:0", &campaign)).await;
    let secret = [
        ("kind", "=npc"),
        ("title", "Der Verräter"),
        ("body", "Es ist der König"),
        ("visibility", "=dms"),
    ];
    bot.ask(submit(1, "wm:k:add-entry:1", &secret)).await;
    let page = bot.ask(click(5, "wm:k:show:1")).await;
    assert!(text(&page).contains("Winterkrieg"));
    assert!(!page.to_string().contains("Verräter"));
    let hidden = bot.ask(click(5, "wm:k:show-entry:1")).await;
    assert!(text(&hidden).contains("gibt es nicht"));
    let quest = [
        ("title", "Drachenhort"),
        ("description", "Ein Drache."),
        ("start", "31.12.2099 19:30"),
        ("hours", "2"),
        ("players", "1-4"),
    ];
    bot.ask(submit(1, "wm:q:create:0", &quest)).await;
    let page = bot
        .ask(as_user(1, component("wm:k:assign:1", 3, &["1"])))
        .await;
    assert!(text(&page).contains("**Kampagne:** Winterkrieg"));
    bot.stop().await;
}

/// Players trade, auction and craft, only with Discord interactions.
#[tokio::test]
async fn players_deal_with_each_other_in_discord() {
    let mut bot = Session::start().await;
    let all = Feature::OPTIONAL.map(Feature::id);
    bot.ask(as_user(1, component("wm:s:features:0", 3, &all)))
        .await;
    let sheet = [("name", "Mira"), ("classes", "Magier 1"), ("level", "1")];
    for (user, id) in [(5, 1), (6, 2)] {
        bot.ask(submit(user, "wm:c:create:0", &sheet)).await;
        bot.ask(click(1, &format!("wm:m:approve:{id}"))).await;
    }
    let gold = [
        ("name", "Gold"),
        ("symbol", "GP"),
        ("scope", "=account"),
        ("decimals", "0"),
        ("uses", "=trade"),
    ];
    let page = bot.ask(submit(1, "wm:e:save-currency:0", &gold)).await;
    assert!(text(&page).contains("handelbar"), "{page}");
    let list = [("lines", "Heiltrank\nKräuter")];
    bot.ask(submit(1, "wm:b:import:0", &list)).await;
    let page = bot.ask(click(1, "wm:b:switch-trade:1:on")).await;
    assert!(text(&page).contains("Handelbar"), "{page}");
    for (character, good, amount) in [(1, "Heiltrank", "3"), (2, "Gold", "100")] {
        let booking = [("good", good), ("amount", amount), ("note", "Start")];
        bot.ask(submit(1, &format!("wm:e:correct:{character}"), &booking))
            .await;
    }

    // A trade for user 6; user 1 is not concerned.
    let offer = [
        ("person", "@6"),
        ("character", "=1"),
        ("give", "1 heiltrank"),
        ("want", "30 Gold"),
    ];
    let page = bot.ask(submit(5, "wm:t:create:0", &offer)).await;
    assert!(text(&page).contains("Du gibst: 1 × Heiltrank"), "{page}");
    let foreign = bot.ask(click(1, "wm:t:ask-accept:1")).await;
    assert!(text(&foreign).contains("nicht mehr"));
    let form = bot.ask(click(6, "wm:t:ask-accept:1")).await;
    assert_eq!(form["custom_id"], "wm:t:accept:1");
    let accept = [("character", "=2")];
    let done = bot.ask(submit(6, "wm:t:accept:1", &accept)).await;
    assert!(text(&done).contains("Angenommen"), "{done}");
    bot.expect_post("post 1005", "<@6> hat deinen Handel").await;
    let unknown = [("person", "@6"), ("character", "=1"), ("give", "1 Drache")];
    let unknown = bot.ask(submit(5, "wm:t:create:0", &unknown)).await;
    assert!(text(&unknown).contains("„Drache“ gibt es weder"));

    // An auction with a bid and a purchase at once.
    let auction = [
        ("character", "=1"),
        ("goods", "2 × Heiltrank"),
        ("price", "10 Gold"),
        ("buyout", "40"),
        ("hours", "24"),
    ];
    let page = bot.ask(submit(5, "wm:a:create:0", &auction)).await;
    assert!(text(&page).contains("Sofortkauf: 40 GP"), "{page}");
    let found = [("search", "trank")];
    let found = bot.ask(submit(6, "wm:a:search:0", &found)).await;
    assert!(text(&found).contains("2 × Heiltrank · 10 GP"));
    let bid = |amount| [("character", "=2"), ("amount", amount)];
    let low = bot.ask(submit(6, "wm:a:bid:1", &bid("9"))).await;
    assert!(text(&low).contains("zu niedrig"));
    let page = bot.ask(submit(6, "wm:a:bid:1", &bid("12"))).await;
    assert!(text(&page).contains("12 GP · <@6>"), "{page}");
    let bought = bot.ask(submit(6, "wm:a:bid:1", &bid("40"))).await;
    assert!(text(&bought).contains("Sofort gekauft"), "{bought}");
    let account = bot.ask(click(5, "wm:e:account:0")).await;
    assert!(text(&account).contains("Gold: 70 GP"), "{account}");

    // Three potions become herbs, at once.
    let recipe = [
        ("count", "5"),
        ("ingredients", "3 Heiltrank\n10 Gold"),
        ("hours", "0"),
    ];
    let denied = bot.ask(submit(5, "wm:f:create:2", &recipe)).await;
    assert!(text(&denied).contains("Dafür fehlt dir"));
    bot.ask(submit(1, "wm:f:create:2", &recipe)).await;
    let who = [("character", "=2")];
    let preview = bot.ask(submit(6, "wm:f:preview:1", &who)).await;
    assert!(text(&preview).contains("• 10 GP"), "{preview}");
    let confirm = &preview["components"][0]["components"][0]["custom_id"];
    let confirm = confirm.as_str().unwrap().to_owned();
    bot.ask(click(6, &confirm)).await;
    let again = bot.ask(click(6, &confirm)).await;
    assert!(text(&again).contains("inzwischen geändert"));
    let account = bot.ask(click(6, "wm:e:account:0")).await;
    assert!(text(&account).contains("5 × Kräuter") && text(&account).contains("Gold: 20 GP"));
    bot.stop().await;
}

/// A page can be older than the data. Nothing that happened meanwhile is
/// overwritten or stays unnoticed.
#[tokio::test]
async fn old_pages_do_not_overwrite_newer_changes() {
    let mut bot = Session::start().await;
    let all = Feature::OPTIONAL.map(Feature::id);
    bot.ask(as_user(1, component("wm:s:features:0", 3, &all)))
        .await;
    let sheet = |level| [("name", "Mira"), ("classes", "Magier"), ("level", level)];
    bot.ask(submit(5, "wm:c:create:0", &sheet("1"))).await;
    let approve = |report: &Value| {
        let id = &report["components"][0]["components"][0]["custom_id"];
        id.as_str().unwrap().to_owned()
    };
    let old = approve(&bot.ask(click(1, "wm:m:show:1")).await);
    bot.ask(submit(5, "wm:c:save:1", &sheet("20"))).await;
    let hint = bot.ask(click(1, &old)).await;
    assert!(text(&hint).contains("Level: 1 → 20"), "{hint}");
    let hero = bot.ask(click(5, "wm:c:show:1")).await;
    assert!(text(&hero).contains("wartet auf Prüfung"), "{hero}");
    // It is only a hint, so the moderator can approve anyway.
    bot.ask(click(1, &approve(&hint))).await;
    let hero = bot.ask(click(5, "wm:c:show:1")).await;
    assert!(text(&hero).contains("freigegeben"), "{hero}");

    let currency = [
        ("name", "Gold"),
        ("symbol", "Gold"),
        ("scope", "=account"),
        ("decimals", "0"),
    ];
    bot.ask(submit(1, "wm:e:save-currency:0", &currency)).await;
    let correction = [("good", "gold"), ("amount", "10"), ("note", "Fest")];
    bot.ask(submit(1, "wm:e:correct:1", &correction)).await;
    bot.ask(submit(1, "wm:b:import:0", &[("lines", "Seil")]))
        .await;
    let offer = |price, stock| [("currency", "=1"), ("price", price), ("stock", stock)];
    bot.ask(submit(1, "wm:b:create-offer:1", &offer("1", "3")))
        .await;
    let form = bot.ask(click(1, "wm:b:edit-offer:1")).await;
    let form = form["custom_id"].as_str().unwrap().to_owned();
    let order = [("character", "=1"), ("count", "2")];
    let preview = bot.ask(submit(5, "wm:b:quote:1", &order)).await;
    let confirm = &preview["components"][0]["components"][0]["custom_id"];
    let confirm = confirm.as_str().unwrap().to_owned();
    assert!(text(&bot.ask(click(5, &confirm)).await).contains("Gekauft"));
    // Only the price was changed, so the sold pieces stay sold.
    let page = bot.ask(submit(1, &form, &offer("2", "3"))).await;
    assert!(text(&page).contains("2 Gold · noch 1"), "{page}");
    let page = bot.ask(submit(1, &form, &offer("2", "5"))).await;
    assert!(text(&page).contains("Vorrat hat sich"), "{page}");
    bot.ask(click(1, "wm:b:switch-offer:1:off")).await;
    let page = bot.ask(click(1, "wm:b:show-offer:1")).await;
    assert!(text(&page).contains("noch 1"), "{page}");
    bot.stop().await;
}

/// Problems of Discord with one message or one answer lose nothing.
#[tokio::test]
async fn failures_of_discord_lose_and_block_nothing() {
    let mut bot = Session::start().await;
    let features = ["characters", "rules"];
    bot.ask(as_user(1, component("wm:s:features:0", 3, &features)))
        .await;
    let sheet = [("name", "Mira"), ("classes", "Magier 1"), ("level", "1")];
    // Discord always fails with messages to user 66, user 6 blocks them.
    for (user, id) in [(66, 1), (5, 2), (6, 3)] {
        bot.ask(submit(user, "wm:c:create:0", &sheet)).await;
        bot.ask(click(1, &format!("wm:m:approve:{id}"))).await;
    }
    bot.expect_post("post 1005", "freigegeben").await;

    let community = Arc::clone(&bot.bot);
    let community = &community.panel.community;
    let mut tries = 0;
    while !community.has_inbox(6) {
        tries += 1;
        assert!(tries < 100, "the message never reached the inbox");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    bot.loses_answers.store(true, Ordering::SeqCst);
    bot.ask(click(6, "wm:home:0:0")).await;
    let home = bot.ask(click(6, "wm:home:0:0")).await;
    assert!(text(&home).contains("freigegeben"), "{home}");

    // A rule whose thread Discord has archived.
    let rule = |title| [("category", "Kampf"), ("title", title), ("body", "Vorteil")];
    bot.ask(submit(1, "wm:r:save:0", &rule("Flanke"))).await;
    let post = westmarch_core::quests::Post {
        channel: 900,
        message: 8,
    };
    community.set_rule_post(1, post).unwrap();
    bot.ask(click(1, "wm:r:publish:1")).await;
    bot.expect_post("edit 900", "Flanke").await;
    bot.ask(submit(1, "wm:r:save:1", &rule("Flankieren"))).await;
    bot.ask(click(1, "wm:r:publish:1")).await;
    bot.expect_post("edit 900", "Flankieren").await;
    let threads = bot.posts.iter().filter(|(kind, _)| kind == "thread 900");
    let names: Vec<_> = threads.map(|(_, body)| body["name"].clone()).collect();
    assert_eq!(names, [Value::Null, json!("Flankieren")]);
    bot.stop().await;
}

/// Approving compares the submitted sheet with the one on D&D Beyond. Loading
/// itself is left out, because tests must not contact D&D Beyond.
#[tokio::test]
async fn approving_shows_changes_on_dnd_beyond() {
    let mut bot = Session::start().await;
    bot.ask(as_user(1, component("wm:s:features:0", 3, &["characters"])))
        .await;
    let running = Arc::clone(&bot.bot);
    let sheet = |level| Sheet {
        name: "Mira ".into(),
        classes: format!("Wizard {level}"),
        level,
        beyond_id: Some(77),
        contents: Some(Vec::new()),
    };
    let load = |user, purpose, sheet| {
        let actor = Actor {
            user,
            admin: user == 1,
            ..Actor::default()
        };
        running.panel.loaded(actor, purpose, sheet)
    };
    let approve = |id| Purpose::Approve { id, revision: 0 };
    for _ in 0..2 {
        load(5, Purpose::Create, Ok(sheet(1)));
    }
    let foreign = load(5, approve(1), Ok(sheet(1)));
    assert!(foreign.text.contains("Dafür fehlt dir"), "{}", foreign.text);

    let hint = load(1, approve(1), Ok(sheet(3)));
    assert!(hint.text.contains("seit dem Einreichen verändert"));
    assert!(hint.text.contains("Level: 1 → 3"), "{}", hint.text);
    let hint = load(1, approve(1), Err(anyhow::anyhow!("offline")));
    assert!(hint.text.contains("unbekannt"), "{}", hint.text);
    let queue = bot.ask(click(1, "wm:m:queue:0")).await;
    assert!(text(&queue).ends_with(": 2"), "{queue}");
    // Without a change there is no hint.
    let queue = load(1, approve(1), Ok(sheet(1)));
    assert!(queue.text.ends_with(": 1"), "{}", queue.text);
    let queue = bot.ask(click(1, "wm:m:approve-anyway:2:0")).await;
    assert!(text(&queue).ends_with(": 0"), "{queue}");
    bot.stop().await;
}

/// The same complete, private report is available in Discord and the browser.
#[tokio::test]
async fn character_report_lists_every_feature_and_explains_the_match() {
    use westmarch_core::beyond::{Entry, EntryKind};

    let mut bot = Session::start().await;
    let admin = Actor {
        user: 1,
        admin: true,
        ..Actor::default()
    };
    let player = Actor {
        user: 5,
        ..Actor::default()
    };
    let entry = |name: &str, homebrew| Entry {
        kind: EntryKind::Feature,
        name: name.into(),
        homebrew,
    };
    let entries = vec![
        entry("Synthetic allowed", false),
        entry("Synthetic unknown", false),
        entry("Synthetic blocked", false),
        entry("Synthetic homebrew", true),
    ];
    let sheet = |contents| Sheet {
        name: "Synthetic hero".into(),
        classes: "Wizard 1".into(),
        level: 1,
        beyond_id: Some(77),
        contents: Some(contents),
    };
    let guild = &bot.bot.panel.community;
    guild
        .configure(&admin, |settings| {
            settings.allowed_content.insert("synthetic allowed".into());
            settings.allowed_content.insert("synthetic homebrew".into());
            settings.blocked_content.insert("synthetic blocked".into());
            settings.blocked_content.insert("homebrew".into());
            Ok(())
        })
        .unwrap();
    guild
        .create_character(&player, sheet(entries.clone()))
        .unwrap();
    let report = text(&bot.ask(click(1, "wm:m:show:1")).await);
    assert!(report.contains("⛔ 2 gesperrt · ❔ 1 auf keiner Liste · ✅ 1 erlaubt"));
    assert!(report.contains("⛔ Merkmal: Synthetic blocked — Name auf Sperrliste"));
    assert!(report.contains("⛔ Merkmal: Synthetic homebrew · Homebrew — Homebrew gesperrt"));
    assert!(report.contains("❔ Merkmal: Synthetic unknown — Kein Listentreffer"));
    assert!(report.contains("✅ Merkmal: Synthetic allowed — Name auf Erlaubnisliste"));
    let denied = text(&bot.ask(click(6, "wm:m:show:1")).await);
    assert!(!denied.contains("Synthetic"));
    assert!(denied.contains("Dafür fehlt dir"));

    // Long reports must not lose entries in the Discord attachment or the
    // browser's full text. Neither path contacts D&D Beyond.
    let panel = &bot.bot.panel;
    let guild = &panel.community;
    guild.set_language(Language::En).unwrap();
    let mut many = entries;
    for number in 0..100 {
        many.push(entry(&format!("Synthetic extra {number:03}"), false));
    }
    guild.create_character(&player, sheet(many)).unwrap();
    let modules = panel.modules.snapshot();
    let view = panel.web(admin, "wm:m:show:2", &Input::default(), &modules);
    let ui::Reply::Show(view) = view else {
        panic!("expected a report");
    };
    assert!(view
        .text
        .contains("⛔ 2 blocked · ❔ 101 on no list · ✅ 1 allowed"));
    assert!(view.text.contains("Synthetic extra 099 — no list match"));
    let full = view.text.clone();
    let data = view.into_data();
    assert!(data.content.unwrap().chars().count() <= 2000);
    let files = data.attachments.unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file, full.into_bytes());
    let refused = panel.web(player, "wm:m:show:2", &Input::default(), &modules);
    assert!(matches!(refused, ui::Reply::Say(text) if !text.contains("Synthetic")));
    bot.stop().await;
}

/// Loading takes time, so Discord is told to wait and the page follows. Files
/// from anywhere but Discord are never fetched.
#[tokio::test]
async fn imports_wait_and_refuse_foreign_files() {
    let mut bot = Session::start().await;
    bot.ask(as_user(1, component("wm:s:features:0", 3, &["characters"])))
        .await;
    let link = submit(5, "wm:c:load-create:0", &[("link", "kein Link")]);
    assert!(text(&bot.ask(link).await).contains("kein Link zu einem Charakter"));

    let mut upload = submit(5, "wm:c:load-create:0", &[("link", "")]);
    let file = json!({"type": 19, "id": 4, "custom_id": "file", "values": ["9"]});
    let field = json!({"type": 18, "id": 3, "component": file});
    let fields = upload["data"]["components"].as_array_mut().unwrap();
    fields.push(field);
    upload["data"]["resolved"] = json!({"attachments": {"9": {
        "id": "9", "filename": "a.json", "size": 1, "url": "https://127.0.0.1/a.json",
        "proxy_url": "https://127.0.0.1/a.json",
    }}});
    let waiting = bot.ask(upload).await;
    assert!(waiting["content"].is_null());
    let page = bot.expect_post("replaced", "nicht lesbar").await;
    assert_eq!(page["attachments"], json!([]));
    bot.stop().await;
}

/// Every page and form keeps the limits of Discord, otherwise it is refused.
#[tokio::test]
async fn pages_respect_discord_limits() {
    fn check(value: &Value, in_form: bool) {
        let length = |key: &str| value[key].as_str().map_or(0, |t| t.chars().count());
        if in_form {
            assert!(length("title") <= 45, "{value}");
            let label = if value["type"] == 18 { 45 } else { 100 };
            assert!(length("label") <= label, "{value}");
        } else {
            let label = if value["type"] == 2 { 80 } else { 100 };
            assert!(length("label") <= label, "{value}");
            assert!(length("content") <= 2000, "{value}");
        }
        assert!(length("description") <= 100, "{value}");
        assert!(length("placeholder") <= 150, "{value}");
        assert!(length("custom_id") <= 100, "{value}");
        if let Some(options) = value["options"].as_array() {
            assert!((1..=25).contains(&options.len()), "{value}");
        }
        for part in ["components", "options"] {
            let parts = value[part].as_array();
            if part == "components" {
                assert!(parts.is_none_or(|p| p.len() <= 5), "{value}");
            }
            parts.into_iter().flatten().for_each(|v| check(v, in_form));
        }
        if value["component"].is_object() {
            check(&value["component"], in_form);
        }
    }

    let mut bot = Session::start().await;
    let all = Feature::OPTIONAL.map(Feature::id);
    bot.ask(as_user(1, component("wm:s:features:0", 3, &all)))
        .await;
    let long = |max: usize| "ä".repeat(max);
    let (name, classes, body) = (long(80), long(100), long(1600));
    let sheet = [
        ("name", name.as_str()),
        ("classes", &classes),
        ("level", "1"),
    ];
    for id in 1..=25 {
        bot.ask(submit(5, "wm:c:create:0", &sheet)).await;
        bot.ask(click(1, &format!("wm:m:approve:{id}"))).await;
    }
    let (description, warnings) = (long(1000), long(300));
    let quest = [
        ("title", name.as_str()),
        ("description", &description),
        ("start", "31.12.2099 19:30"),
        ("hours", "48"),
        ("players", "1-25"),
    ];
    bot.ask(submit(1, "wm:q:create:0", &quest)).await;
    let more = [
        ("levels", "1-20"),
        ("warnings", &warnings),
        ("hidden", &warnings),
    ];
    bot.ask(submit(1, "wm:q:save-more:1", &more)).await;
    let rule = [
        ("category", &name[..100]),
        ("title", &name),
        ("body", &body),
    ];
    for id in 1..=30 {
        bot.ask(submit(1, "wm:r:save:0", &rule)).await;
        bot.ask(click(1, &format!("wm:r:publish:{id}"))).await;
    }
    // Economy and campaigns with the longest texts and largest numbers.
    let short = long(40);
    let other = "ö".repeat(40);
    let currency = |scope, name| {
        [
            ("name", name),
            ("symbol", short.as_str()),
            ("scope", scope),
            ("decimals", "4"),
            ("uses", "=trade"),
        ]
    };
    for (scope, name) in [("=account", &short), ("=character", &other)] {
        bot.ask(submit(1, "wm:e:save-currency:0", &currency(scope, name)))
            .await;
    }
    let most = "99999.9999";
    let rule = [("from", "=1"), ("give", most), ("to", "=2"), ("get", most)];
    bot.ask(submit(1, "wm:e:create-rule:0", &rule)).await;
    let rule = [
        ("give", most),
        ("get", most),
        ("level", most),
        ("fee", most),
        ("min", "1"),
    ];
    bot.ask(submit(1, "wm:e:save-rule:1", &rule)).await;
    // Every name exists only once.
    let item_name = |id: u32| format!("{}{id:02}", long(78));
    let offer = [
        ("currency", "=2"),
        ("price", most),
        ("stock", "999999999"),
        ("person", "999999999"),
        ("level", "1"),
    ];
    for id in 1..=30 {
        let new_name = item_name(id);
        let item = [
            ("name", new_name.as_str()),
            ("category", &name[..100]),
            ("rarity", &name[..100]),
            ("source", &classes),
            ("description", &description),
        ];
        bot.ask(submit(1, "wm:b:save-item:0:character", &item))
            .await;
        bot.ask(submit(1, &format!("wm:b:create-offer:{id}"), &offer))
            .await;
        let campaign = [("title", name.as_str()), ("summary", &description)];
        bot.ask(submit(1, "wm:k:save:0", &campaign)).await;
        let entry = [
            ("kind", "=world"),
            ("title", name.as_str()),
            ("body", &body[..3000]),
            ("visibility", "=public"),
        ];
        bot.ask(submit(1, "wm:k:add-entry:1", &entry)).await;
    }
    let first = item_name(1);
    let give = [("good", first.as_str()), ("amount", "1000"), ("note", "x")];
    let booked = bot.ask(submit(1, "wm:e:correct:1", &give)).await;
    assert_eq!(text(&booked), "Gebucht.");
    bot.ask(click(1, "wm:b:switch-trade:1:on")).await;
    let (goods, price) = (format!("1 {first}"), format!("9999.9999 {short}"));
    for _ in 1..=25 {
        let trade = [
            ("person", "@1"),
            ("character", "=1"),
            ("give", &goods),
            ("want", &price),
        ];
        let page = bot.ask(submit(5, "wm:t:create:0", &trade)).await;
        check(&page, false);
        let auction = [
            ("character", "=1"),
            ("goods", goods.as_str()),
            ("price", &price),
            ("buyout", most),
            ("hours", "24"),
        ];
        check(&bot.ask(submit(5, "wm:a:create:0", &auction)).await, false);
    }
    let ingredients = [goods.as_str(); 10].join("\n");
    let recipe = [
        ("count", "999999999"),
        ("ingredients", ingredients.as_str()),
        ("hours", "8760"),
        ("min", "1"),
    ];
    bot.ask(submit(1, "wm:f:create:1", &recipe)).await;

    // A map with a layer and more markers than fit into a menu.
    bot.offer_map("a.png", 1100, 800);
    let map = [
        ("title", name.as_str()),
        ("visibility", "=all"),
        ("name", "=a.png"),
    ];
    for id in ["wm:w:add:0", "wm:w:add:1"] {
        bot.offer_map("a.png", 1100, 800);
        bot.ask(submit(1, id, &map)).await;
        check(&bot.expect_post("replaced", &name).await, false);
    }
    bot.offer_map(&format!("{}.png", long(96)), 9, 9);
    let pin = [
        ("title", name.as_str()),
        ("body", &description),
        ("visibility", "=dms"),
        ("place", "1099, 799"),
    ];
    for _ in 0..26 {
        let page = bot.ask(submit(1, "wm:w:save-pin:1:0:0", &pin)).await;
        check(&page, false);
    }
    let pages = [
        "home:0:0",
        "c:list:0",
        "c:new:0",
        "c:import:0",
        "c:retire:1",
        "m:queue:0",
        "m:all:0",
        "m:show:1",
        "m:ask-xp:1",
        "m:ask-reject:1",
        "q:list:0",
        "q:show:1",
        "q:new:0",
        "q:edit:1",
        "q:more:1",
        "q:publish:1",
        "q:players:1",
        "q:cancel:1",
        "r:list:0",
        "r:list:1",
        "r:show:1",
        "r:edit:1",
        "r:ask-search:0",
        "r:manage:0",
        "r:versions:1",
        "r:new:0",
        "s:show:0",
        "s:ask-quests:0",
        "s:ask-levels:0",
        "s:ask-rewards:0",
        "s:ask-contents:0",
        "s:table:0",
        "e:manage:0",
        "e:show-currency:1",
        "e:new-currency:0",
        "e:edit-currency:1",
        "e:ask-rewards:1",
        "e:show-rule:1",
        "e:new-rule:0",
        "e:edit-rule:1",
        "e:ask-slots:0",
        "e:ask-correct:1",
        "b:list:1",
        "b:items:0",
        "b:show-item:1",
        "b:new-item:0:account",
        "b:edit-item:1",
        "b:ask-import:0",
        "b:offers:0",
        "b:show-offer:1",
        "b:ask-offer:0",
        "b:edit-offer:1",
        "e:ask-market:0",
        "t:list:0",
        "t:new:0",
        "a:list:0",
        "a:show:1",
        "f:list:0",
        "f:manage:0",
        "f:new:1",
        "f:edit:1",
        "k:list:0",
        "k:show:1",
        "k:show:1:1",
        "k:new:0",
        "k:edit:1",
        "k:new-entry:1",
        "k:show-entry:1",
        "k:edit-entry:1",
        "k:versions:1",
        "k:choose:1",
        "w:list:0",
        "w:whole:1",
        "w:check:1:0:0:0",
        "w:new:0",
        "w:new:1",
        "w:manage:1",
        "w:edit:1",
        "w:ask-delete:1",
        "w:ask-pin:1:0:0:0",
        "w:edit-pin:1:1:0",
        "w:ask-fog:1:1:49151:49151",
    ];
    for page in pages {
        let data = bot.ask(click(1, &format!("wm:{page}"))).await;
        check(&data, data["title"].is_string());
    }
    for page in [
        "c:list:0",
        "c:show:1",
        "c:history:1",
        "q:apply:1",
        "q:show:1",
        "e:account:0",
        "e:history:0",
        "e:exchanges:0",
        "b:list:0",
        "b:ask-buy:1",
        "b:inventory:1",
        "t:list:0",
        "t:new:0",
        "a:list:0",
        "a:new:0",
        "a:ask-search:0",
        "a:show:1",
        "f:list:0",
        "f:ask:1",
        "k:show:1",
    ] {
        let data = bot.ask(click(5, &format!("wm:{page}"))).await;
        check(&data, data["title"].is_string());
    }
    // Previews, and the menus that open forms.
    for (user, id, choice) in [
        (5, "wm:e:ask-exchange:0", "1"),
        (5, "wm:b:ask-use:1", "1"),
        (1, "wm:w:layer:1", "2"),
    ] {
        let form = bot.ask(as_user(user, component(id, 3, &[choice]))).await;
        assert!(form["title"].is_string(), "{form}");
        check(&form, true);
    }
    for (user, id) in [(5, "wm:f:pick:0"), (1, "wm:f:recipe:0"), (1, "wm:t:pick:0")] {
        let page = bot.ask(as_user(user, component(id, 3, &["1"]))).await;
        assert!(page["components"][0].is_object(), "{page}");
        check(&page, false);
    }
    let who = [("character", "=1")];
    let preview = bot.ask(submit(5, "wm:f:preview:1", &who)).await;
    assert!(preview["components"][0].is_object(), "{preview}");
    check(&preview, false);
    // The seller cannot bid, so the administrator opens this form.
    let own = [
        ("name", name.as_str()),
        ("classes", &classes),
        ("level", "1"),
    ];
    bot.ask(submit(1, "wm:c:create:0", &own)).await;
    bot.ask(click(1, "wm:m:approve:26")).await;
    let form = bot.ask(click(1, "wm:a:ask-bid:1")).await;
    assert!(form["title"].is_string(), "{form}");
    check(&form, true);
    let order = [("character", "=1"), ("count", "1000")];
    for id in ["wm:e:quote:1", "wm:b:quote:1"] {
        check(&bot.ask(submit(5, id, &order)).await, false);
    }
    let search = [("search", name.as_str())];
    check(&bot.ask(submit(5, "wm:r:search:0", &search)).await, false);
    for id in ["wm:i:show:0", "wm:n:show:0"] {
        check(&bot.ask(click(1, id)).await, false);
    }
    for id in [
        "wm:i:ask:0",
        "wm:i:order:0",
        "wm:s:ask-ai:0",
        "wm:s:ask-backups:0",
    ] {
        let form = bot.ask(click(1, id)).await;
        assert!(form["title"].is_string(), "{form}");
        check(&form, true);
    }
    bot.stop().await;
}

fn custom_ids(data: &Value) -> Vec<&str> {
    let rows = data["components"].as_array().unwrap();
    let components = rows
        .iter()
        .flat_map(|row| row["components"].as_array().unwrap());
    components
        .map(|component| component["custom_id"].as_str().unwrap())
        .collect()
}

/// Add a map from the folder, look around, set a pin and hide it in the fog.
#[tokio::test]
async fn maps_are_explored_in_discord() {
    let mut bot = Session::start().await;
    bot.ask(as_user(1, component("wm:s:features:0", 3, &["maps"])))
        .await;
    bot.offer_map("welt.png", 3000, 2000);
    let form = bot.ask(click(1, "wm:w:new:0")).await;
    assert!(form.to_string().contains("welt.png"));
    let denied = bot.ask(click(5, "wm:w:new:0")).await;
    assert!(text(&denied).contains("Dafür fehlt dir"));

    let new = [
        ("title", "Nordland"),
        ("visibility", "=all"),
        ("name", "=welt.png"),
    ];
    bot.ask(submit(1, "wm:w:add:0", &new)).await;
    let page = bot.expect_post("replaced", "Nordland").await;
    assert_eq!(page["attachments"][0]["filename"], "map.jpg");
    assert_eq!(page["attachments"][0]["description"], "Nordland");

    // The smallest level shows everything: only zooming in is possible.
    let list = bot.ask(click(5, "wm:w:list:0")).await;
    assert_eq!(
        list["components"][0]["components"][0]["options"][0]["value"],
        "1"
    );
    let whole = bot
        .ask(as_user(5, component("wm:w:pick:0", 3, &["1"])))
        .await;
    let ids = custom_ids(&whole);
    assert!(!ids
        .iter()
        .any(|id| id.contains("ask-") || id.contains("manage")));
    let disabled = |data: &Value, row: usize, button: usize| {
        data["components"][row]["components"][button]["disabled"] == true
    };
    assert!((0..4).all(|button| disabled(&whole, 0, button)));
    assert!(!disabled(&whole, 1, 0) && disabled(&whole, 1, 1));
    // Every button must have its own ID, also at the edge.
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());

    let zoomed = bot.ask(click(5, ids[4])).await;
    assert!(text(&zoomed).contains("1:2"));
    let right = custom_ids(&zoomed)[3].to_owned();
    let moved = bot.ask(click(5, &right)).await;
    assert!(disabled(&moved, 0, 3) && !disabled(&moved, 0, 0));

    let pin = [
        ("title", "Drachenhort"),
        ("body", "Vorsicht!"),
        ("visibility", "=all"),
        ("place", "1500, 1000"),
    ];
    let placed = bot.ask(submit(1, "wm:w:save-pin:1:0:0", &pin)).await;
    assert!(text(&placed).contains("Vorsicht!"));
    let chosen = component("wm:w:pin:1:0:1500:1000", 3, &["1"]);
    let seen = bot.ask(as_user(5, chosen.clone())).await;
    assert!(text(&seen).contains("Vorsicht!"));

    // Fog hides the pin from players, but not from the DM.
    bot.ask(submit(1, "wm:w:fog:1:0:1500:1000", &[("change", "=on")]))
        .await;
    let hidden = bot.ask(as_user(5, chosen.clone())).await;
    assert!(text(&hidden).contains("gibt es nicht"));
    let checked = bot.ask(click(1, "wm:w:check:1:0:1500:1000")).await;
    assert!(!text(&checked).contains("Drachenhort"));
    let reveal = [("change", "=reveal"), ("parts", "=4")];
    bot.ask(submit(1, "wm:w:fog:1:0:1500:1000", &reveal)).await;
    let seen = bot.ask(as_user(5, chosen)).await;
    assert!(text(&seen).contains("Vorsicht!"));

    // A page without a picture removes the one shown before.
    let mut back = click(5, "wm:w:list:0");
    back["message"]["attachments"] = json!([{
        "id": "1", "filename": "map.jpg", "size": 1, "url": "https://x", "proxy_url": "https://x",
    }]);
    assert_eq!(bot.ask(back).await["attachments"], json!([]));

    bot.ask(click(1, "wm:w:delete:1")).await;
    let gone = bot.ask(click(1, "wm:w:whole:1")).await;
    assert!(text(&gone).contains("gibt es nicht"));
    bot.stop().await;
}

#[tokio::test]
async fn modules_are_administered_and_opened() {
    let mut bot = Session::start().await;
    let modules = bot.modules.clone();
    let home = json!({"id": "9", "name": "westmarch", "type": 1});
    let home = bot.ask(interaction(2, false, home)).await;
    assert!(text(&home).contains(westmarch_core::ORIGINAL));
    // Characters, safety boundaries, quests and rules are always there.
    let expected = [
        "wm:c:list:0",
        "wm:v:boundaries:0",
        "wm:q:list:0",
        "wm:r:list:0",
        "westmarch:modules",
    ];
    assert_eq!(custom_ids(&home), expected);

    // Disabled modules are invisible to players and cannot be enabled by them.
    let list = bot.ask(component("westmarch:modules", 2, &[])).await;
    assert!(!text(&list).contains("welcome"));
    assert_eq!(list["components"], json!([]));
    let denied = bot.ask(module_command(2, false, "enable", "welcome")).await;
    assert!(text(&denied).contains("Nur Administratoren"));
    assert!(!modules.get("welcome").unwrap().unwrap().enabled);
    let hidden = bot.ask(module_command(4, false, "enable", "")).await;
    assert_eq!(hidden["choices"], json!([]));

    // An administrator gets the module suggested and enables it.
    let suggested = bot.ask(module_command(4, true, "enable", "WILL")).await;
    assert_eq!(suggested["choices"][0]["value"], "welcome");
    bot.ask(module_command(2, true, "enable", "welcome")).await;
    assert!(modules.get("welcome").unwrap().unwrap().enabled);

    // Now every player can pick it from the menu.
    let list = bot.ask(component("westmarch:modules", 2, &[])).await;
    let menu = &list["components"][0]["components"][0];
    assert_eq!(menu["options"][0]["value"], "welcome");
    let opened = bot.ask(component("westmarch:open", 3, &["welcome"])).await;
    assert!(text(&opened).starts_with("**Willkommen**"));

    // Interactions from another server are ignored: the next answer belongs to
    // the following request.
    let mut foreign = module_command(2, true, "disable", "welcome");
    foreign["guild_id"] = json!("43");
    bot.send(foreign);
    let missing = bot.ask(module_command(2, false, "open", "unknown")).await;
    assert!(text(&missing).contains("nicht verfügbar"));
    assert!(modules.get("welcome").unwrap().unwrap().enabled);

    bot.stop().await;
}

#[tokio::test]
async fn modules_with_own_code_work_in_discord() {
    let mut bot = Session::start().await;
    let raw = include_bytes!("../../../../modules/packages/notice-board.wasm");
    install_module(&bot.modules, raw);
    let enabled = |bot: &Session| bot.modules.get("notice-board").unwrap().unwrap().enabled;

    // Before enabling, the administrator sees what the module may do.
    let details = bot
        .ask(module_command(2, true, "enable", "notice-board"))
        .await;
    assert!(text(&details).contains("Private Nachrichten"));
    assert!(!enabled(&bot));
    for id in ["wm:g:on:0:notice-board", "wm:g:list:0"] {
        let denied = bot.ask(click(5, id)).await;
        assert!(text(&denied).contains("Nur Administratoren"));
    }
    let off = bot.ask(click(5, "wm:x:notice-board:0:")).await;
    assert!(text(&off).contains("nicht verfügbar"));
    let on = bot.ask(click(1, custom_ids(&details)[0])).await;
    assert!(text(&on).contains("· aktiv"));
    assert!(enabled(&bot));

    // Players use it like any other page.
    let board = component("westmarch:open", 3, &["notice-board"]);
    let board = bot.ask(as_user(5, board)).await;
    assert!(text(&board).contains("Noch hängt hier nichts"), "{board}");
    assert!(text(&board).ends_with("Modul: Schwarzes Brett"));
    let form = bot.ask(click(5, custom_ids(&board)[0])).await;
    let id = form["custom_id"].as_str().unwrap().to_owned();
    let fields = [
        ("title", "Heiltrank"),
        ("text", "Suche zwei Stück @everyone"),
    ];
    let board = bot.ask(submit(5, &id, &fields)).await;
    assert!(text(&board).contains("Heiltrank · <@5>"));

    let choose = component(custom_ids(&board)[0], 3, &["000001"]);
    let note = bot.ask(as_user(6, choose)).await;
    assert!(text(&note).contains("Suche zwei"));
    let ids = custom_ids(&note);
    assert_eq!(ids[0], "wm:x:notice-board:0:reply:000001");
    let done = bot.ask(click(6, ids[0])).await;
    assert!(text(&done).contains("weitergesagt"));
    bot.expect_post("post 1005", "<@6> meldet sich").await;
    // The module checks its own permissions.
    let denied = click(6, "wm:x:notice-board:0:remove:000001");
    assert!(text(&bot.ask(denied).await).contains("nicht dein Zettel"));

    let off = bot.ask(click(1, "wm:g:off:0:notice-board")).await;
    assert!(text(&off).contains("· deaktiviert"));
    let gone = bot.ask(click(5, "wm:x:notice-board:0:")).await;
    assert!(text(&gone).contains("nicht verfügbar"));
    bot.stop().await;
}

/// The example raffle: money, a timer and a public post.
#[tokio::test]
async fn modules_move_money_and_post_in_discord() {
    let mut bot = Session::start().await;
    bot.ask(as_user(1, component("wm:s:features:0", 3, &["economy"])))
        .await;
    let currency = [("name", "Gold"), ("symbol", "GP"), ("scope", "=account")];
    let currency = [&currency[..], &[("decimals", "0")]].concat();
    bot.ask(submit(1, "wm:e:save-currency:0", &currency)).await;
    let raw = include_bytes!("../../../../modules/packages/raffle.wasm");
    install_module(&bot.modules, raw);

    // Only administrators choose where the module writes.
    let channel = [("channel", "=88")];
    let denied = bot.ask(submit(5, "wm:g:save:0:raffle", &channel)).await;
    assert!(text(&denied).contains("Nur Administratoren"));
    let on = bot.ask(click(1, "wm:g:on:0:raffle")).await;
    assert!(text(&on).contains("noch keiner gewählt"), "{on}");
    let form = bot.ask(click(1, "wm:g:setup:0:raffle")).await;
    assert_eq!(form["custom_id"], "wm:g:save:0:raffle");
    let saved = bot.ask(submit(1, "wm:g:save:0:raffle", &channel)).await;
    assert!(text(&saved).contains("Kanal: <#88>"), "{saved}");

    // A player starts nothing, but buys as long as the money lasts.
    let options = [("price", "4"), ("hours", "1")];
    let denied = bot.ask(submit(5, "wm:x:raffle:0:start:1", &options)).await;
    assert!(text(&denied).contains("Gerade läuft keine"));
    let page = bot.ask(submit(1, "wm:x:raffle:0:start:1", &options)).await;
    assert!(text(&page).contains("Im Topf: 0 GP"), "{page}");
    let community = Arc::clone(&bot.bot.panel.community);
    let administrator = Actor {
        user: 1,
        admin: true,
        ..Actor::default()
    };
    let (owner, gold) = (Owner::Account(5), Good::Currency(1));
    community
        .correct_goods(&administrator, owner, gold, 5, "Fest")
        .unwrap();
    let page = bot.ask(click(5, "wm:x:raffle:0:buy:4")).await;
    assert!(text(&page).contains("Im Topf: 4 GP"), "{page}");
    let poor = bot.ask(click(5, "wm:x:raffle:0:buy:4")).await;
    assert!(text(&poor).contains("reicht es nicht"));
    // Nobody can end it with a made-up click.
    bot.ask(click(5, "wm:x:raffle:0:draw")).await;
    assert_eq!(community.account(5).unwrap().goods.count(gold), 1);

    // The time has come. The bot itself looks for timers every 30 seconds.
    assert_eq!(community.due_timers(i64::MAX).unwrap().len(), 1);
    let module = bot.modules.get("raffle").unwrap().unwrap();
    let request = Request {
        action: "draw".into(),
        by_timer: true,
        ..Request::default()
    };
    let programs = &bot.bot.panel.programs;
    programs
        .run(&community, &Actor::default(), &module, request)
        .unwrap();
    bot.bot.changed.notify_one();
    bot.expect_post("post 88", "<@5> gewinnt die Tombola: 4 GP")
        .await;
    assert!(community.due_timers(i64::MAX).unwrap().is_empty());
    let history = bot.ask(click(5, "wm:e:history:0")).await;
    assert!(text(&history).contains("+4 GP · Modul · Tombola: Gewinn"));
    bot.stop().await;
}

/// A module sends something to the website of the operator and shows the reply.
#[tokio::test]
async fn modules_use_the_website_of_the_operator() {
    let mut bot = Session::start().await;
    let scores = |headers: axum::http::HeaderMap, body: String| async move {
        assert_eq!(headers["authorization"], "Bearer key");
        assert_eq!(body, r#"{"level":3}"#);
        "x".repeat(2000)
    };
    let app = axum::Router::new().route("/api/scores", axum::routing::post(scores));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let website = format!("http://{}/api", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    // The second request contains the reply, so it is much longer.
    let load = json!({"load": {
        "address": "scores", "action": "loaded", "body": {"level": 3}, "key": "key"
    }});
    let (load, done) = (load.to_string(), r#"{"message":"Geladen"}"#);
    let hex = |text: &str| -> String { text.bytes().map(|b| format!("\\{b:02x}")).collect() };
    let description = "schema_version = 1\ncore_api = 2\nkind = \"program\"\nid = \"scores\"\n\
        version = \"0.1.0\"\npermissions = [\"website\"]\ntitle_de = \"Punkte\"\n\
        title_en = \"Scores\"\nbody_de = \"Text\"\nbody_en = \"Text\"\n";
    let program = format!(
        r#"(module (@custom "westmarch" "{}") (memory (export "memory") 2)
            (data (i32.const 0) "{}") (data (i32.const 4096) "{}")
            (func (export "alloc") (param i32) (result i32) (i32.const 65536))
            (func (export "handle") (param i32 i32) (result i64)
                (if (result i64) (i32.lt_u (local.get 1) (i32.const 1500))
                    (then (i64.const {}))
                    (else (i64.const {})))))"#,
        hex(description),
        hex(&load),
        hex(done),
        load.len(),
        (4096_u64 << 32) + done.len() as u64,
    );
    install_module(&bot.modules, &wat::parse_str(program).unwrap());
    bot.ask(click(1, "wm:g:on:0:scores")).await;
    let failed = bot.ask(click(5, "wm:x:scores:0:go")).await;
    assert!(text(&failed).contains("hat einen Fehler"));
    let wrong = [("website", "http://example.org")];
    let refused = bot.ask(submit(1, "wm:g:save:0:scores", &wrong)).await;
    assert!(text(&refused).contains("Adresse bitte so eingeben"));
    let right = [("website", website.as_str())];
    let saved = bot.ask(submit(1, "wm:g:save:0:scores", &right)).await;
    assert!(text(&saved).contains(&website), "{saved}");

    bot.ask(click(5, "wm:x:scores:0:go")).await;
    let page = bot.expect_post("replaced", "Geladen").await;
    assert!(page.to_string().contains("wm:x:scores:0:"));
    bot.stop().await;
}

#[tokio::test]
async fn administrators_hand_out_rights() {
    let mut bot = Session::start().await;
    // Person 6 has the role 30 without being a moderator.
    let with_role = |interaction: Value| {
        let mut interaction = as_user(6, interaction);
        interaction["member"]["roles"] = json!(["30"]);
        interaction
    };
    let manage = || with_role(component("wm:r:manage:0", 2, &[]));
    assert!(text(&bot.ask(manage()).await).contains("Regeln bearbeiten"));

    let rights = bot.ask(click(1, "wm:s:rights:0")).await;
    assert!(text(&rights).contains("Regeln bearbeiten: Moderatoren"));
    assert!(!text(&rights).contains("Karten"), "maps are off");
    let choose = component("wm:s:right:0", 3, &["edit_rules"]);
    let page = bot.ask(as_user(1, choose)).await;
    let menu = custom_ids(&page)[0].to_owned();
    assert_eq!(menu, "wm:s:right-roles:0:edit_rules");
    // The holder of a right cannot pass it on.
    let own = with_role(component(&menu, 6, &["30"]));
    assert!(text(&bot.ask(own).await).contains("nur Administratoren"));
    let page = bot.ask(as_user(1, component(&menu, 6, &["30"]))).await;
    assert!(text(&page).contains("<@&30>"));
    assert!(text(&bot.ask(manage()).await).starts_with("**"));

    // Only this right, and only as long as the administrators want.
    let queue = with_role(component("wm:m:queue:0", 2, &[]));
    assert!(text(&bot.ask(queue).await).contains("Dafür fehlt dir"));
    bot.ask(click(1, "wm:s:right-admins:0:edit_rules")).await;
    assert!(text(&bot.ask(manage()).await).contains("Dafür fehlt dir"));
    bot.ask(click(1, "wm:s:right-normal:0:edit_rules")).await;
    assert!(bot.bot.panel.community.settings().rights.is_empty());
    bot.stop().await;
}

/// A browser that is signed in on the website, or not yet.
struct Browser {
    client: reqwest::Client,
    url: String,
    cookie: String,
}

impl Browser {
    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        self.client
            .post(format!("{}/api/v1/{path}", self.url))
            .header("Origin", &self.url)
            .header("Cookie", &self.cookie)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .unwrap()
    }

    async fn json(&self, path: &str, body: Value) -> Value {
        let answer = self.post(path, body).await;
        assert_eq!(answer.status(), 200);
        serde_json::from_str(&answer.text().await.unwrap()).unwrap()
    }

    async fn sign_in(&mut self, code: &str) -> u16 {
        let answer = self.post("login", json!({ "code": code })).await;
        if let Some(cookie) = answer.headers().get("set-cookie") {
            let cookie = cookie.to_str().unwrap();
            assert!(cookie.contains("HttpOnly; SameSite=Strict"));
            self.cookie = cookie.split(';').next().unwrap().into();
        }
        answer.status().as_u16()
    }
}

/// The code between the backticks of the page in Discord.
fn code(page: &Value) -> String {
    text(page).split('`').nth(1).unwrap().to_owned()
}

#[tokio::test]
async fn administrators_use_the_website() {
    let mut bot = Session::start().await;
    let url = crate::web::tests::open_for_test(Arc::clone(&bot.bot));
    let logins = &bot.bot.panel.logins;
    logins.set_addresses(vec![url.clone()]);
    // NOTE: Without `no_proxy` the request could leave this computer.
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut browser = Browser {
        client,
        url: url.clone(),
        cookie: String::new(),
    };

    // Nothing without signing in; players get no code, and it would not help.
    let home = json!({ "id": "wm:home:0:0" });
    assert_eq!(browser.post("page", home.clone()).await.status(), 401);
    for path in ["me", "roles", "channels", "people/5", "people?search=a"] {
        let url = format!("{url}/api/v1/{path}");
        let answer = browser.client.get(url).send().await.unwrap();
        assert_eq!(answer.status(), 401, "{path}");
    }
    let denied = bot.ask(click(5, "wm:p:code:0")).await;
    assert!(text(&denied).contains("nur für Administratoren"));
    for stranger in [5, 404] {
        let code = bot.bot.panel.logins.new_code(stranger).unwrap();
        assert_eq!(browser.sign_in(&code).await, 403);
    }

    let page = bot.ask(click(1, "wm:p:code:0")).await;
    assert!(text(&page).contains(&url));
    assert_eq!(browser.sign_in(&code(&page)).await, 200);

    // The same pages as in Discord, except for new codes.
    let shown = browser.json("page", home.clone()).await;
    let shown = shown["page"]["text"].as_str().unwrap();
    assert!(shown.contains(westmarch_core::ORIGINAL));
    let refused = browser.json("page", json!({ "id": "wm:p:code:0" })).await;
    assert!(refused["page"].is_null() && refused["message"].is_string());
    let maps = json!({ "id": "wm:s:features:0", "values": ["maps"] });
    let settings = browser.json("page", maps).await;
    assert_eq!(settings["page"]["rows"][0]["components"][0]["type"], 3);
    assert!(bot.bot.panel.community.settings().has(Feature::Maps));
    let form = browser
        .json("page", json!({ "id": "wm:s:ask-quests:0" }))
        .await;
    assert_eq!(form["form"]["id"], "wm:s:quests:0");
    let fields = json!({ "players": ["3"], "zone": ["Europe/Berlin"], "switches": ["min"] });
    let sent = json!({ "id": "wm:s:quests:0", "fields": fields });
    assert!(browser.json("page", sent).await["page"].is_object());
    assert_eq!(bot.bot.panel.community.settings().min_players, 3);

    // Menus for channels are filled by the website itself, without voice.
    let channels = browser.client.get(format!("{url}/api/v1/channels"));
    let channels = channels.header("Cookie", &browser.cookie).send().await;
    let channels = channels.unwrap().text().await.unwrap();
    let channels: Value = serde_json::from_str(&channels).unwrap();
    let expected = json!([
        {"id": "77", "name": "quests", "forum": false},
        {"id": "79", "name": "regeln", "forum": true},
    ]);
    assert_eq!(channels, expected);

    // Other websites cannot use the session, also with a trick in the DNS.
    let foreign = |name: &str, value: &str| {
        let request = browser.client.post(format!("{url}/api/v1/page"));
        let request = request.header("Cookie", &browser.cookie);
        let request = request.header("Content-Type", "application/json");
        request.header(name, value).body(home.to_string()).send()
    };
    for (name, value) in [("Origin", "http://attacker.invalid"), ("X-Nothing", "")] {
        assert_eq!(foreign(name, value).await.unwrap().status(), 403);
    }
    let index = browser.client.get(&url).header("Host", "attacker.invalid");
    assert_eq!(index.send().await.unwrap().status(), 403);

    // Switching it off ends everything at once.
    let fields = json!({ "port": ["8088"], "public_port": ["8443"] });
    let off = json!({ "id": "wm:s:website:0", "fields": fields });
    browser.json("page", off).await;
    assert_eq!(browser.post("page", home).await.status(), 401);
    bot.stop().await;
}

/// Players use the website from the internet, administrators only as players.
#[tokio::test]
async fn players_use_the_website_on_the_internet() {
    const DOMAIN: &str = "westmarch.example.org";
    let mut bot = Session::start().await;
    let fields = json!({
        "enabled": ["local", "players"], "port": ["8088"],
        "domain": [format!("https://{DOMAIN}/")], "public_port": ["8443"],
    });
    let mut settings = bot.bot.panel.community.settings().website.clone();
    let admin = Actor {
        user: 1,
        admin: true,
        roles: Vec::new(),
    };
    let panel = &bot.bot.panel;
    let input = Input::new(Vec::new(), serde_json::from_value(fields).unwrap(), None);
    let modules = panel.modules.snapshot();
    panel.web(admin, "wm:s:website:0", &input, &modules);
    settings.domain = Some(DOMAIN.into());
    assert_eq!(panel.community.settings().website, settings);
    assert!(panel.community.settings().has(Feature::PlayerWebsite));

    let (internet, port, trusted) = crate::web::tests::open_internet_for_test(&bot.bot, DOMAIN);
    let url = format!("https://{DOMAIN}");
    let logins = &bot.bot.panel.logins;
    logins.set_internet(Some((url.clone(), InternetState::Ready)));
    let client = reqwest::Client::builder()
        .no_proxy()
        .add_root_certificate(reqwest::Certificate::from_pem(trusted.as_bytes()).unwrap())
        .resolve(DOMAIN, ([127, 0, 0, 1], port).into())
        .build()
        .unwrap();
    // The router maps port 443; here the client does it.
    let mut browser = Browser {
        client,
        url,
        cookie: String::new(),
    };

    let answer = browser.client.get(&browser.url).send().await.unwrap();
    assert_eq!(answer.status(), 200);
    assert!(answer.headers().contains_key("strict-transport-security"));
    // Files of strangers are refused.
    assert_eq!(browser.post("upload", json!({})).await.status(), 401);

    let page = bot.ask(click(5, "wm:p:code:0")).await;
    assert!(text(&page).contains(DOMAIN));
    assert!(!page.to_string().contains("ask-website"));
    let answer = browser.post("login", json!({ "code": code(&page) })).await;
    let cookie = answer.headers()["set-cookie"].to_str().unwrap().to_owned();
    assert!(cookie.ends_with("HttpOnly; SameSite=Strict; Secure"));
    browser.cookie = cookie.split(';').next().unwrap().into();
    let home = json!({ "id": "wm:home:0:0" });
    let shown = browser.json("page", home.clone()).await;
    assert!(shown["page"]["text"].is_string());
    let get = async |path: &str| {
        let request = browser.client.get(format!("{}/api/v1/{path}", browser.url));
        let answer = request.header("Cookie", &browser.cookie).send().await;
        answer.unwrap().text().await.unwrap()
    };
    // Channels may be hidden from players in Discord.
    assert_eq!(get("channels").await, "[]");

    // The session of the internet does not work in the local network.
    let local = crate::web::tests::open_for_test(Arc::clone(&bot.bot));
    let mut at_home = Browser {
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        url: local,
        cookie: browser.cookie.clone(),
    };
    assert_eq!(at_home.post("page", home.clone()).await.status(), 401);
    let logins = &bot.bot.panel.logins;
    assert_eq!(at_home.sign_in(&logins.new_code(5).unwrap()).await, 200);

    // Administrators have no special rights on the internet.
    assert_eq!(browser.sign_in(&logins.new_code(1).unwrap()).await, 200);
    let refused = browser.json("page", json!({ "id": "wm:s:show:0" })).await;
    let refused = refused["message"].as_str().unwrap();
    assert!(refused.contains("nur Administratoren"), "{refused}");
    let menu = browser.json("page", home.clone()).await;
    assert!(!menu.to_string().contains("wm:s:"));

    // Portals of others keep a token of their own, as long as they are allowed.
    const PORTAL: &str = "https://portal.example.org";
    let api = format!("{}/api/v1", browser.url);
    let portal = |method: reqwest::Method, path: &str| {
        let request = browser.client.request(method, format!("{api}/{path}"));
        request.header("Origin", PORTAL)
    };
    let login = |code: String| {
        let request = portal(reqwest::Method::POST, "login");
        let request = request.header("Content-Type", "application/json");
        request.body(json!({ "code": code }).to_string())
    };
    let logins = &bot.bot.panel.logins;
    let code = logins.new_code(5).unwrap();
    assert_eq!(login(code.clone()).send().await.unwrap().status(), 403);
    let admin = Actor {
        user: 1,
        admin: true,
        roles: Vec::new(),
    };
    let allow = |portals: &[&str]| {
        let portals = portals.iter().map(|p| p.to_string()).collect();
        let change = |s: &mut Settings| {
            s.website.portals = portals;
            Ok(())
        };
        bot.bot.panel.community.configure(&admin, change).unwrap();
    };
    allow(&[PORTAL]);
    let asked = portal(reqwest::Method::OPTIONS, "login")
        .send()
        .await
        .unwrap();
    assert_eq!(asked.status(), 204);
    assert_eq!(asked.headers()["access-control-allow-origin"], PORTAL);
    let answer = login(code).send().await.unwrap();
    assert_eq!(answer.status(), 200);
    assert!(!answer.headers().contains_key("set-cookie"));
    let answer: Value = serde_json::from_str(&answer.text().await.unwrap()).unwrap();
    let token = format!("Bearer {}", answer["token"].as_str().unwrap());
    for path in ["me", "characters", "quests", "rules"] {
        let request = portal(reqwest::Method::GET, path);
        let answer = request
            .header("Authorization", &token)
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 200, "{path}");
        // Neither without a token nor with the cookie of our own website.
        let request = portal(reqwest::Method::GET, path).header("Cookie", &browser.cookie);
        assert_eq!(request.send().await.unwrap().status(), 401, "{path}");
    }
    allow(&[]);
    let request = portal(reqwest::Method::GET, "me").header("Authorization", &token);
    let answer = request.send().await.unwrap();
    assert_eq!(answer.status(), 401);
    assert!(!answer.headers().contains_key("access-control-allow-origin"));

    // Switching it off ends every session at once.
    let off = |s: &mut Settings| {
        s.features.remove(&Feature::PlayerWebsite);
        Ok(())
    };
    let admin = Actor {
        user: 1,
        admin: true,
        roles: Vec::new(),
    };
    bot.bot.panel.community.configure(&admin, off).unwrap();
    assert_eq!(browser.post("page", home.clone()).await.status(), 401);
    assert_eq!(at_home.post("page", home).await.status(), 401);
    internet.close().await;
    bot.stop().await;
}

/// Characters are created on the website from an uploaded file.
#[tokio::test]
async fn a_test_never_writes_to_people() {
    let mut bot = Session::start().await;
    let guild = Arc::clone(&bot.bot.panel.community);
    guild.set_test(true).unwrap();
    let character = [("name", "Mira"), ("classes", "Wizard 1"), ("level", "1")];
    bot.ask(submit(5, "wm:c:create:0", &character)).await;
    bot.ask(click(1, "wm:m:approve:1")).await;
    let mut tries = 0;
    while !guild.has_inbox(5) {
        tries += 1;
        assert!(tries < 100, "the message never reached the inbox");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let home = text(&bot.ask(click(5, "wm:home:0:0")).await);
    assert!(
        home.contains("Testmodus") && home.contains("Mira"),
        "{home}"
    );
    assert!(bot.posts.is_empty(), "{:?}", bot.posts);
    bot.stop().await;
}

#[tokio::test]
async fn administrators_make_backups() {
    let mut bot = Session::start().await;
    let refused = bot.ask(click(5, "wm:n:show:0")).await.to_string();
    assert!(refused.contains("nur Administratoren"), "{refused}");
    let page = bot.ask(click(1, "wm:n:show:0")).await.to_string();
    assert!(page.contains("Noch keine Sicherung"), "{page}");
    assert!(page.contains("Automatische Sicherungen sind aus"));
    bot.ask(submit(1, "wm:s:backups:0", &[("days", "7"), ("keep", "3")]))
        .await;
    bot.ask(as_user(1, component("wm:s:features:0", 3, &["backups"])))
        .await;
    let page = bot.ask(click(1, "wm:n:show:0")).await.to_string();
    assert!(page.contains("alle 7 Tage"), "{page}");

    bot.ask(click(1, "wm:n:now:0")).await;
    let page = bot
        .expect_post("replaced", "✅ Gesichert")
        .await
        .to_string();
    assert!(page.contains("Vorhanden: 1"), "{page}");
    bot.stop().await;
}

#[tokio::test]
async fn administrators_see_new_versions() {
    let mut bot = Session::start().await;
    let home = |user| click(user, "wm:home:0:0");
    let version = "9.0.0".to_owned();
    bot.bot.panel.new_version.set(version, "https://x".into());
    // Off until somebody chooses it.
    assert!(!bot.ask(home(1)).await.to_string().contains("9.0.0"));
    // NOTE: Never switch this on before the bot starts, or it asks GitHub. Now
    // it would notice only after ten minutes.
    bot.ask(as_user(
        1,
        component("wm:s:features:0", 3, &["update_hints"]),
    ))
    .await;
    assert!(bot.ask(home(1)).await.to_string().contains("9.0.0"));
    assert!(!bot.ask(home(5)).await.to_string().contains("9.0.0"));
    bot.stop().await;
}

#[tokio::test]
async fn website_accepts_uploaded_files() {
    let bot = Session::start().await;
    let url = crate::web::tests::open_for_test(Arc::clone(&bot.bot));
    let mut browser = Browser {
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        url,
        cookie: String::new(),
    };
    let code = bot.bot.panel.logins.new_code(1).unwrap();
    assert_eq!(browser.sign_in(&code).await, 200);
    let form = json!({ "id": "wm:c:load-create:0", "file": true, "fields": {} });
    assert_eq!(browser.post("upload", json!({})).await.status(), 200);
    let answer = browser.json("page", form).await;
    // The file has arrived, but it is not a character.
    assert!(answer["page"]["text"].is_string(), "{answer}");
    bot.stop().await;
}

/// Imitation of a provider: answers in turn and passes on what it was asked.
async fn start_provider(answers: Vec<(StatusCode, &str)>) -> (Provider, Received) {
    let (sender, received) = mpsc::unbounded_channel();
    let answers: Vec<_> = answers
        .into_iter()
        .map(|(status, text)| {
            let choice = json!({"finish_reason": "stop", "message": {"content": text}});
            (status, json!({ "choices": [choice] }))
        })
        .collect();
    let answers = Arc::new(Mutex::new(answers.into_iter()));
    let answer = move |headers: axum::http::HeaderMap, Json(body): Json<Value>| async move {
        assert_eq!(headers["authorization"], "Bearer very-secret");
        sender.send(("asked".into(), body)).unwrap();
        let (status, answer) = answers.lock().await.next().expect("too many questions");
        (status, Json(answer))
    };
    let app = Router::new().route("/v1/chat/completions", post(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let provider = Provider::new(&address, "test-model", "very-secret").unwrap();
    (provider, received)
}

/// Everyone asks, only administrators give orders, and nothing happens without
/// their click.
#[tokio::test]
async fn the_ai_answers_and_proposes() {
    let rule = r#"{"remark": "Gern.", "commands": [
        {"do": "draft_rule", "category": "Reisen", "title": "Reittiere", "body": "Kein Fliegen."},
        {"do": "offer_item", "item": "Seil", "currency": "Gold", "price": "1"}]}"#;
    let (provider, mut asked) = start_provider(vec![
        // Whatever the AI says to a player, it stays a text.
        (StatusCode::OK, rule),
        (
            StatusCode::OK,
            "[Discord](https://attacker.example) @everyone",
        ),
        (StatusCode::UNAUTHORIZED, "wrong key very-secret"),
        (StatusCode::OK, rule),
        (StatusCode::OK, rule),
        (StatusCode::OK, r#"{"remark": "Welche Regel?"}"#),
    ])
    .await;
    let mut bot = Session::start_with(Some(provider)).await;
    let question = [("text", "Darf ich fliegen?")];
    let off = bot.ask(submit(5, "wm:i:send-question:0", &question)).await;
    assert!(text(&off).contains("ausgeschaltet"));
    bot.ask(as_user(1, component("wm:s:features:0", 3, &["ai"])))
        .await;
    let page = bot.ask(click(5, "wm:i:show:0")).await;
    assert!(text(&page).contains("127.0.0.1"));
    assert_eq!(custom_ids(&page), ["wm:i:ask:0", "wm:home:0:0"]);

    // Asking: the text only, also for administrators.
    bot.ask(submit(1, "wm:i:send-question:0", &question)).await;
    let page = bot.expect_post("replaced", "draft_rule").await;
    assert!(!custom_ids(&page).iter().any(|id| id.contains(":do:")));
    let (_, body) = next(&mut asked).await;
    assert_eq!(body["model"], "test-model");
    assert!(body["messages"][1]["content"]
        .to_string()
        .contains("fliegen?"));
    bot.ask(submit(5, "wm:i:send-question:0", &question)).await;
    let page = bot.expect_post("replaced", "attacker").await;
    assert!(!text(&page).contains("](") && page["allowed_mentions"]["parse"] == json!([]));
    // Errors of the provider can quote secrets, so they are never shown.
    bot.ask(submit(5, "wm:i:send-question:0", &question)).await;
    let page = bot.expect_post("replaced", "lehnt den Schlüssel ab").await;
    assert!(!page.to_string().contains("very-secret"));

    // Orders.
    let order = [("text", "Regel: niemand fliegt")];
    for id in ["order", "send-order", "do", "drop"] {
        let id = format!("wm:i:{id}:1");
        let refused = bot.ask(submit(5, &id, &order)).await;
        assert!(text(&refused).contains("nur Administratoren"), "{id}");
    }
    bot.ask(submit(1, "wm:i:send-order:0", &order)).await;
    let page = bot.expect_post("replaced", "Vorschlag der KI").await;
    assert!(text(&page).contains("Kein Fliegen."));
    assert_eq!(custom_ids(&page), ["wm:i:do:1", "wm:i:drop:1"]);
    let admin = Actor {
        user: 1,
        admin: true,
        roles: vec![],
    };
    let community = Arc::clone(&bot.bot.panel.community);
    let rules = || community.all_rules(&admin).unwrap().len();
    bot.ask(click(1, "wm:i:drop:1")).await;
    let expired = bot.ask(click(1, "wm:i:do:1")).await;
    assert!(text(&expired).contains("gilt nicht mehr"));
    assert_eq!(rules(), 0);

    bot.ask(submit(1, "wm:i:send-order:0", &order)).await;
    bot.expect_post("replaced", "Vorschlag der KI").await;
    bot.ask(click(1, "wm:i:do:2")).await;
    let page = bot.expect_post("replaced", "Ergebnis").await;
    let page = text(&page);
    assert!(
        page.contains("1. ✅") && page.contains("2. ❌ Diese Funktion ist aus"),
        "{page}"
    );
    // A second click does not repeat it.
    let expired = bot.ask(click(1, "wm:i:do:2")).await;
    assert!(text(&expired).contains("gilt nicht mehr"));
    assert_eq!(rules(), 1);

    bot.ask(submit(1, "wm:i:send-order:0", &order)).await;
    let page = bot.expect_post("replaced", "Welche Regel?").await;
    assert!(custom_ids(&page).contains(&"wm:i:order:0"));

    // Nobody can ask anymore, and the provider is not even called.
    let limits = [("person", "0"), ("day", "0")];
    bot.ask(submit(1, "wm:s:ai:0", &limits)).await;
    bot.ask(submit(5, "wm:i:send-question:0", &question)).await;
    bot.expect_post("replaced", "Morgen geht es weiter").await;
    bot.stop().await;
}

/// The owner's Discord and authenticated browser pages are private.
#[tokio::test]
async fn safety_boundaries_are_private_and_can_be_deleted() {
    let mut bot = Session::start().await;
    let form = bot.ask(click(5, "wm:v:edit-boundaries:0")).await;
    assert_eq!(form["custom_id"], "wm:v:save-boundaries:0");
    let secret = "synthetic safety limit";
    let saved = bot
        .ask(submit(5, "wm:v:save-boundaries:0", &[("hard", secret)]))
        .await;
    assert!(text(&saved).contains(secret));
    let other = bot.ask(click(6, "wm:v:boundaries:0")).await;
    assert!(!text(&other).contains(secret));
    let panel = &bot.bot.panel;
    let modules = panel.modules.snapshot();
    let player = Actor {
        user: 5,
        ..Actor::default()
    };
    let other = Actor {
        user: 1,
        admin: true,
        ..Actor::default()
    };
    for (actor, accessible) in [(player, true), (other, false)] {
        let reply = panel.web(actor, "wm:v:boundaries:0", &Input::default(), &modules);
        let ui::Reply::Show(view) = reply else {
            panic!("expected private safety boundaries page");
        };
        assert_eq!(view.text.contains(secret), accessible);
        assert!(view.into_data().attachments.is_none());
    }
    bot.ask(click(5, "wm:v:delete-all-boundaries:0")).await;
    let cleared = bot.ask(click(5, "wm:v:boundaries:0")).await;
    assert!(!text(&cleared).contains(secret));
}
