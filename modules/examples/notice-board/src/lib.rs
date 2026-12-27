//! Example module: players pin up notes, others reply to them.
//!
//! It shows pages, menus, forms, stored data, characters and messages. Copy
//! this folder to start a module of your own.
use serde::{Deserialize, Serialize};
use westmarch_module::{
    characters, delete, get, list, module, send, set, Answer, Choice, Field, Form, Page, Request,
    Style,
};

module!("module.toml", answer);

const MAX_NOTES: usize = 25;

#[derive(Serialize, Deserialize)]
struct Note {
    author: String,
    title: String,
    text: String,
    time: i64,
}

fn answer(request: Request) -> Result<Answer, String> {
    // Buttons that belong to a note end with its number, e.g. `reply:7`.
    let (action, number) = request
        .action
        .split_once(':')
        .unwrap_or((&request.action, ""));
    match action {
        "open" => show(&request, request.choice()),
        "new" => Ok(note_form(&request)),
        "save" => save(&request),
        "reply" => reply(&request, number),
        "remove" => remove(&request, number),
        _ => board(&request),
    }
}

fn key(number: &str) -> String {
    format!("note/{number}")
}

fn board(request: &Request) -> Result<Answer, String> {
    let notes: Vec<(String, Note)> = list("note/")?;
    let mut text = format!("**{}**", request.t("Schwarzes Brett", "Notice board"));
    if notes.is_empty() {
        text += "\n";
        text += request.t("Noch hängt hier nichts.", "Nothing here yet.");
    }
    for (_, note) in &notes {
        text += &format!(
            "\n- {} · <@{}> · <t:{}:R>",
            note.title, note.author, note.time
        );
    }
    let options = notes.iter().map(|(key, note)| Choice {
        value: key.trim_start_matches("note/").into(),
        label: note.title.clone(),
        description: String::new(),
    });
    let page = Page::new(text)
        .menu("open", request.t("Zettel lesen", "Read a note"), options)
        .button(
            "new",
            request.t("Zettel aufhängen", "Pin up a note"),
            Style::Primary,
        );
    Ok(page.into())
}

fn show(request: &Request, number: &str) -> Result<Answer, String> {
    let Some(note) = get::<Note>(&key(number))? else {
        return board(request);
    };
    // Characters make it clear who is asking.
    let all = characters()?;
    let names = all.iter().filter(|c| c.player == note.author);
    let names: Vec<_> = names.map(|c| format!("{} ({})", c.name, c.level)).collect();
    let mut text = format!("**{}**\n<@{}>", note.title, note.author);
    if !names.is_empty() {
        text += &format!(" · {}", names.join(", "));
    }
    text += &format!("\n\n{}", note.text);

    let mut page = Page::new(text);
    if note.author != request.person.id {
        let label = request.t("Ich bin dabei", "Count me in");
        page = page.button(format!("reply:{number}"), label, Style::Success);
    }
    if may_remove(request, &note) {
        let label = request.t("Abnehmen", "Take down");
        page = page.button(format!("remove:{number}"), label, Style::Danger);
    }
    Ok(page
        .button("board", request.t("Zurück", "Back"), Style::Secondary)
        .into())
}

/// NOTE: Check permissions again for every action. A button can be older than
/// the current state.
fn may_remove(request: &Request, note: &Note) -> bool {
    request.person.moderator || note.author == request.person.id
}

fn note_form(request: &Request) -> Answer {
    Form::new("save", request.t("Neuer Zettel", "New note"))
        .field(Field {
            id: "title".into(),
            label: request.t("Überschrift", "Title").into(),
            ..Field::default()
        })
        .field(Field {
            id: "text".into(),
            label: "Text".into(),
            hint: request
                .t("Was suchst oder bietest du?", "What do you need or offer?")
                .into(),
            long: true,
            ..Field::default()
        })
        .into()
}

fn save(request: &Request) -> Result<Answer, String> {
    if list::<Note>("note/")?.len() >= MAX_NOTES {
        let text = request.t("Das Brett ist voll.", "The board is full.");
        return Ok(Answer::Message(text.into()));
    }
    let note = Note {
        author: request.person.id.clone(),
        title: request.field("title").chars().take(80).collect(),
        text: request.field("text").chars().take(1500).collect(),
        time: request.time,
    };
    if note.title.is_empty() || note.text.is_empty() {
        let text = request.t("Bitte beides ausfüllen.", "Please fill in both.");
        return Ok(Answer::Message(text.into()));
    }
    let number = get::<u32>("next")?.unwrap_or(1);
    set("next", number + 1)?;
    // Leading zeros keep the notes in order.
    set(&key(&format!("{number:06}")), note)?;
    board(request)
}

fn reply(request: &Request, number: &str) -> Result<Answer, String> {
    let Some(note) = get::<Note>(&key(number))? else {
        return board(request);
    };
    let text = format!(
        "<@{}> {} „{}“.",
        request.person.id,
        request.t("meldet sich auf deinen Zettel", "replies to your note"),
        note.title
    );
    send(&note.author, &text)?;
    let text = request.t("Ich habe es weitergesagt.", "I passed it on.");
    Ok(Answer::Message(text.into()))
}

fn remove(request: &Request, number: &str) -> Result<Answer, String> {
    match get::<Note>(&key(number))? {
        Some(note) if !may_remove(request, &note) => {
            let text = request.t("Das ist nicht dein Zettel.", "This is not your note.");
            return Ok(Answer::Message(text.into()));
        }
        Some(_) => delete(&key(number))?,
        None => {}
    }
    board(request)
}
