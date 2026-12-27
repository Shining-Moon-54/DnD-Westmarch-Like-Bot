//! Requests of the page in the browser, `/api/v1/…`. Answers are JSON.
//! Buttons, menus and forms use the format of Discord, so that every page has
//! to be written only once.
use super::{login::Entrance, Website};
use crate::discord::{
    maps::MAX_UPLOAD,
    ui::{Form, Input, Reply, UploadedFile, View},
    Person, Place,
};
use anyhow::Error;
use axum::{
    body::{to_bytes, Body},
    extract::{ConnectInfo, DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, net::SocketAddr, sync::Arc};
use westmarch_core::{
    guild::{Actor, Guild},
    settings::{Feature, Origin, Right},
    summary, ORIGINAL, VERSION,
};

const COOKIE: &str = "westmarch";
/// Forms have at most five fields with 4000 characters each.
const MAX_REQUEST: usize = 256 * 1024;
/// Files of characters. Only whoever may edit maps can send larger ones.
const MAX_CHARACTER_FILE: usize = 10 * 1024 * 1024;

type Site = State<Arc<Website>>;

pub(super) fn routes() -> Router<Arc<Website>> {
    Router::new()
        .route("/info", get(info))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/page", post(page))
        .route("/people", get(people))
        .route("/people/{id}", get(person))
        .route("/roles", get(roles))
        .route("/channels", get(channels))
        .route("/characters", get(characters))
        .route("/quests", get(quests))
        .route("/rules", get(rules))
        .route("/upload", post(upload))
        .layer(DefaultBodyLimit::max(MAX_REQUEST))
}

/// An error with a text for the person.
struct Failure(StatusCode, String);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

type Answer = Result<Json<Value>, Failure>;

impl Website {
    fn failure(&self, status: StatusCode, de: &str, en: &str) -> Failure {
        let language = self.bot.panel.community.settings().language;
        Failure(status, language.text(de, en).to_owned())
    }

    fn discord_unreachable(&self) -> Failure {
        self.failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "Discord antwortet gerade nicht. Bitte gleich noch einmal versuchen.",
            "Discord is not answering. Please try again in a moment.",
        )
    }

    /// Whoever sends the request, with the current permissions.
    ///
    /// NOTE: Every request except signing in must call this first.
    async fn visitor(&self, headers: &HeaderMap) -> Result<Visitor, Failure> {
        let signed_out = || {
            self.failure(
                StatusCode::UNAUTHORIZED,
                "Bitte mit einem neuen Code aus Discord anmelden.",
                "Please sign in with a new code from Discord.",
            )
        };
        let entrance = self.entrance(headers);
        let token = token(headers, &entrance).ok_or_else(signed_out)?;
        let logins = &self.bot.panel.logins;
        let user = logins.user(token, &entrance).ok_or_else(signed_out)?;
        match self.allowed(user).await? {
            Some(person) => Ok(Visitor {
                token: token.to_owned(),
                person,
            }),
            None => {
                logins.sign_out(token);
                Err(signed_out())
            }
        }
    }

    /// The person, if the website is open for them right now.
    async fn allowed(&self, user: u64) -> Result<Option<Person>, Failure> {
        let person = self.bot.person(user).await;
        let mut person = person.map_err(|_| self.discord_unreachable())?;
        // NOTE: The administration stays in the local network (decision of the
        // owner). On the internet, administrators have the rights of their
        // roles only.
        if let (Origin::Internet, Some(person)) = (self.origin, &mut person) {
            person.actor.admin = false;
        }
        let settings = self.bot.panel.community.settings();
        Ok(person.filter(|person| settings.website_is_open_for(&person.actor, self.origin)))
    }
}

struct Visitor {
    token: String,
    person: Person,
}

/// NOTE: Browsers do not send our cookie from other websites. A portal keeps
/// the token itself and sends it as `Authorization: Bearer …`. Never accept the
/// cookie from a portal, or it could act for people who only use our website.
fn token<'a>(headers: &'a HeaderMap, entrance: &Entrance) -> Option<&'a str> {
    if entrance.portal.is_some() {
        let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
        return value.strip_prefix("Bearer ");
    }
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    cookies
        .split(';')
        .find_map(|cookie| cookie.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

/// NOTE: `HttpOnly` hides the token from scripts, `SameSite=Strict` keeps
/// other websites from using it. `Secure` is impossible without HTTPS.
fn cookie(origin: Origin, token: &str, seconds: u32) -> [(header::HeaderName, String); 1] {
    let secure = match origin {
        Origin::Internet => "; Secure",
        Origin::LocalNetwork => "",
    };
    let value =
        format!("{COOKIE}={token}; Path=/; Max-Age={seconds}; HttpOnly; SameSite=Strict{secure}");
    [(header::SET_COOKIE, value)]
}

/// What the page needs before signing in.
async fn info(State(site): Site) -> Json<Value> {
    let language = site.bot.panel.community.settings().language;
    Json(json!({
        "language": language.text("de", "en"),
        "version": VERSION,
        "project": ORIGINAL,
    }))
}

#[derive(Deserialize)]
struct Login {
    code: String,
}

async fn login(
    State(site): Site,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(login): Json<Login>,
) -> Result<Response, Failure> {
    let logins = &site.bot.panel.logins;
    let entrance = site.entrance(&headers);
    let (token, user) = logins
        .redeem(&login.code, &entrance, from.ip())
        .map_err(|error| Failure(StatusCode::FORBIDDEN, site.bot.panel.explain(&error)))?;
    match site.allowed(user).await {
        Ok(Some(person)) if entrance.portal.is_some() => {
            let mut answer = about(&person);
            answer["token"] = token.into();
            Ok(Json(answer).into_response())
        }
        Ok(Some(person)) => {
            let cookie = cookie(site.origin, &token, 7 * 24 * 60 * 60);
            Ok((cookie, Json(about(&person))).into_response())
        }
        other => {
            logins.sign_out(&token);
            Err(other.err().unwrap_or_else(|| {
                let settings = site.bot.panel.community.settings();
                let (de, en) = if settings.has(Feature::PlayerWebsite) {
                    (
                        "Die Webseite ist nur für Mitglieder des Servers.",
                        "The website is for members of the server only.",
                    )
                } else {
                    (
                        "Die Webseite ist nur für Administratoren.",
                        "The website is for administrators only.",
                    )
                };
                site.failure(StatusCode::FORBIDDEN, de, en)
            }))
        }
    }
}

async fn logout(State(site): Site, headers: HeaderMap) -> Response {
    let entrance = site.entrance(&headers);
    if let Some(token) = token(&headers, &entrance) {
        site.bot.panel.logins.sign_out(token);
    }
    if entrance.portal.is_some() {
        return Json(json!({})).into_response();
    }
    (cookie(site.origin, "", 0), Json(json!({}))).into_response()
}

fn about(person: &Person) -> Value {
    json!({ "name": person.name, "admin": person.actor.admin })
}

async fn me(State(site): Site, headers: HeaderMap) -> Answer {
    Ok(Json(about(&site.visitor(&headers).await?.person)))
}

#[derive(Deserialize)]
struct PageRequest {
    /// ID of a button, menu or form.
    id: String,
    #[serde(default)]
    values: Vec<String>,
    #[serde(default)]
    fields: HashMap<String, Vec<String>>,
    /// Whether the last upload belongs to this form.
    #[serde(default)]
    file: bool,
}

async fn page(State(site): Site, headers: HeaderMap, Json(request): Json<PageRequest>) -> Answer {
    let visitor = site.visitor(&headers).await?;
    let upload = site.bot.panel.logins.take_upload(&visitor.token);
    let file = upload.filter(|_| request.file).map(UploadedFile::Content);
    let input = Input::new(request.values, request.fields, file);
    let actor = visitor.person.actor;

    // The pages read and write the database, which must not stop the bot.
    let (bot, same_actor) = (Arc::clone(&site.bot), actor.clone());
    let reply = tokio::task::spawn_blocking(move || {
        let modules = bot.panel.modules.snapshot();
        bot.panel.web(same_actor, &request.id, &input, &modules)
    });
    let crashed = || Failure(StatusCode::INTERNAL_SERVER_ERROR, "Error / Fehler".into());
    let answer = match reply.await.map_err(|_| crashed())? {
        Reply::Show(view) => page_json(view),
        Reply::Say(text) => json!({ "message": text }),
        Reply::Ask(form) => form_json(form),
        Reply::Work(work) => page_json(site.bot.work(work, actor).await.ok_or_else(crashed)?),
    };
    // Queued messages and posts are sent right away.
    site.bot.changed.notify_one();
    Ok(Json(answer))
}

fn page_json(view: View) -> Value {
    let picture = view.picture.map(|picture| {
        json!({
            "data": format!("data:image/jpeg;base64,{}", STANDARD.encode(picture.jpeg)),
            "description": picture.description,
        })
    });
    json!({ "page": { "text": view.text, "rows": view.rows, "picture": picture } })
}

fn form_json(form: Form) -> Value {
    json!({ "form": { "id": form.id, "title": form.title, "fields": form.fields } })
}

/// Keep a file for the form that is sent next.
///
/// NOTE: `content` is still on its way when this starts. Nothing is read before
/// the check of the visitor, or strangers could fill the memory.
async fn upload(State(site): Site, headers: HeaderMap, content: Body) -> Answer {
    let visitor = site.visitor(&headers).await?;
    let settings = site.bot.panel.community.settings();
    let limit = if visitor.person.actor.may(&settings, Right::EditMaps) {
        MAX_UPLOAD
    } else {
        MAX_CHARACTER_FILE
    };
    let too_large = |_| {
        site.failure(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Die Datei ist zu groß.",
            "The file is too large.",
        )
    };
    let content = to_bytes(content, limit).await.map_err(too_large)?;
    let logins = &site.bot.panel.logins;
    logins.keep_upload(&visitor.token, content.into());
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct Search {
    search: String,
}

fn entry(id: u64, name: &str) -> Value {
    // As text, because JavaScript cannot hold such large numbers.
    json!({ "id": id.to_string(), "name": name })
}

fn places(site: &Website, found: Result<Vec<Place>, Error>) -> Answer {
    let found = found.map_err(|_| site.discord_unreachable())?;
    let entries = found.iter().map(|place| {
        let mut entry = entry(place.id, &place.name);
        entry["forum"] = place.forum.into();
        entry
    });
    Ok(Json(entries.collect()))
}

/// People whose name begins with the search text.
async fn people(State(site): Site, headers: HeaderMap, Query(query): Query<Search>) -> Answer {
    site.visitor(&headers).await?;
    let text = query.search.trim();
    if text.is_empty() {
        return Ok(Json(json!([])));
    }
    let found = site.bot.search_people(text).await;
    let found = found.map_err(|_| site.discord_unreachable())?;
    let entries = found.iter().map(|(id, name)| entry(*id, name));
    Ok(Json(entries.collect()))
}

/// Name of a person who is mentioned on a page.
async fn person(State(site): Site, headers: HeaderMap, Path(id): Path<u64>) -> Answer {
    site.visitor(&headers).await?;
    let person = site.bot.person(id).await;
    let person = person.map_err(|_| site.discord_unreachable())?;
    let name = person.map(|person| person.name);
    Ok(Json(json!({ "name": name })))
}

async fn roles(State(site): Site, headers: HeaderMap) -> Answer {
    site.visitor(&headers).await?;
    places(&site, site.bot.roles().await)
}

/// NOTE: For administrators only, because players must not learn the names of
/// channels that Discord hides from them.
async fn channels(State(site): Site, headers: HeaderMap) -> Answer {
    if !site.visitor(&headers).await?.person.actor.admin {
        return Ok(Json(json!([])));
    }
    places(&site, site.bot.channels().await)
}

// ---- Data for portals with own pages --------------------------------------

/// Read community data for the visitor, unless the feature is off.
async fn read(
    site: &Website,
    headers: &HeaderMap,
    feature: Feature,
    read: impl FnOnce(&Guild, &Actor) -> Result<Value, Error> + Send + 'static,
) -> Answer {
    let actor = site.visitor(headers).await?.person.actor;
    let guild = Arc::clone(&site.bot.panel.community);
    if !guild.settings().has(feature) {
        return Err(site.failure(
            StatusCode::NOT_FOUND,
            "Diese Funktion ist ausgeschaltet.",
            "This feature is switched off.",
        ));
    }
    let failed = |text| Failure(StatusCode::INTERNAL_SERVER_ERROR, text);
    let answer = tokio::task::spawn_blocking(move || read(&guild, &actor)).await;
    let answer = answer.map_err(|_| failed("Error / Fehler".into()))?;
    let answer = answer.map_err(|error| failed(site.bot.panel.explain(&error)))?;
    Ok(Json(answer))
}

/// The visitor's own characters.
async fn characters(State(site): Site, headers: HeaderMap) -> Answer {
    read(&site, &headers, Feature::Characters, |guild, actor| {
        let characters = guild.own_characters(actor)?;
        Ok(characters.iter().map(summary::own_character).collect())
    })
    .await
}

/// Current quests that the visitor may see.
async fn quests(State(site): Site, headers: HeaderMap) -> Answer {
    read(&site, &headers, Feature::Quests, |guild, actor| {
        Ok(guild.quests(actor)?.iter().map(summary::quest).collect())
    })
    .await
}

/// Published rules.
async fn rules(State(site): Site, headers: HeaderMap) -> Answer {
    read(&site, &headers, Feature::Rules, |guild, _| {
        Ok(guild.rules("")?.iter().filter_map(summary::rule).collect())
    })
    .await
}
