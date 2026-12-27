//! Pages of modules with own code, `wm:x:<module>:0:<action>`, and their
//! administration, `wm:g:<action>:0:<module>`. `westmarch_core::programs`
//! runs the code; this file only translates its answers for Discord.
use super::{
    characters::{home_button, unknown},
    panel::{Modules, Panel},
    ui::{
        button, field, line, menu, option, paragraph, parse_number, server_menu, Context, Form,
        Input, Reply, View, Work,
    },
};
use anyhow::Result;
use twilight_model::{
    channel::{
        message::component::{ButtonStyle, SelectDefaultValue, SelectMenuType},
        ChannelType,
    },
    id::Id,
};
pub use westmarch_core::programs::Answer;
use westmarch_core::{
    guild::refusal,
    modules::{Installed, Kind, ModuleState, Package, Permission},
    programs::{self, Page, Request, Style},
    settings::{parse_website, ModuleSettings},
};

/// A click, choice or form that belongs to the module.
pub fn run(
    cx: &Context,
    panel: &Panel,
    module: &Installed,
    action: &str,
    input: &Input,
) -> Result<Reply> {
    if module.package.kind != Kind::Program {
        return Ok(Reply::Say(unknown(cx)));
    }
    let request = Request {
        action: action.into(),
        values: input.values.clone(),
        fields: input.fields().clone().into_iter().collect(),
        ..Request::default()
    };
    let community = &panel.community;
    let answer = panel.programs.run(community, &cx.actor, module, request)?;
    Ok(match answer {
        Answer::Page(page) => Reply::Show(view(cx, module, page)),
        Answer::Message(text) => Reply::Say(text),
        Answer::Form(form) => Reply::Ask(discord_form(module, form)),
        Answer::Load(load) => Reply::Work(Work::Module(module.package.id.clone(), load)),
    })
}

/// What the module answers after it has loaded something.
///
/// NOTE: Discord has already been told that a page follows, so a form is not
/// possible anymore, and a message becomes a page.
pub fn answered(cx: &Context, module: &Installed, answer: Answer) -> Result<View> {
    match answer {
        Answer::Page(page) => Ok(view(cx, module, page)),
        Answer::Message(text) => {
            let back = button(
                id(module, ""),
                cx.t("Zurück", "Back"),
                ButtonStyle::Secondary,
            );
            Ok(View::new(text).buttons(vec![back, home_button(cx)]))
        }
        Answer::Form(_) | Answer::Load(_) => Err(refusal(
            "Dieses Modul kann das Geladene nicht zeigen.",
            "This module cannot show what it has loaded.",
        )),
    }
}

/// The first page. A module that does not answer with a page makes no sense
/// here, but a message is shown nevertheless.
pub fn open(cx: &Context, panel: &Panel, module: &Installed) -> Result<View> {
    match run(cx, panel, module, "", &Input::default())? {
        Reply::Show(view) => Ok(view),
        Reply::Say(text) => Ok(View::new(text).buttons(vec![home_button(cx)])),
        _ => Err(refusal(
            "Dieses Modul hat keine erste Seite.",
            "This module has no first page.",
        )),
    }
}

/// NOTE: `rest` of our IDs may contain colons, so the module can use them.
fn id(module: &Installed, action: &str) -> String {
    format!("wm:x:{}:0:{action}", module.package.id)
}

fn view(cx: &Context, module: &Installed, page: Page) -> View {
    // The last line shows that this page is not from the bot itself.
    let title = module.package.title(cx.lang());
    let text = format!("{}\n\n-# {}: {title}", page.text, cx.t("Modul", "Module"));
    let mut view = View::new(text);
    for m in page.menus {
        let options = m.options.into_iter();
        let options = options.map(|o| option(&o.label, &o.description, o.value));
        view = view.row(menu(&id(module, &m.id), &m.label, options.collect()));
    }
    let buttons = page.buttons.iter().map(|b| {
        let style = match b.style {
            Style::Primary => ButtonStyle::Primary,
            Style::Secondary => ButtonStyle::Secondary,
            Style::Success => ButtonStyle::Success,
            Style::Danger => ButtonStyle::Danger,
        };
        button(id(module, &b.id), &b.label, style)
    });
    let buttons = buttons.chain([home_button(cx)]);
    view.buttons(buttons.collect())
}

fn discord_form(module: &Installed, form: programs::Form) -> Form {
    let fields = form.fields.into_iter().map(|f| {
        let input = if f.long {
            paragraph(&f.id, f.value, !f.optional, 4000)
        } else {
            line(&f.id, f.value, !f.optional, 4000)
        };
        field(&f.label, &f.hint, input)
    });
    Form {
        id: id(module, &form.id),
        title: form.title,
        fields: fields.collect(),
    }
}

/// Switching modules on and off, for administrators only.
pub fn manage(
    cx: &Context,
    panel: &Panel,
    action: &str,
    module: &str,
    input: &Input,
    modules: &Modules,
) -> Result<Reply> {
    if !cx.actor.admin {
        return Err(refusal(
            "Nur Administratoren dürfen Module ändern.",
            "Only administrators can change modules.",
        ));
    }
    match action {
        "setup" => setup_form(cx, module, modules).map(Reply::Ask),
        "save" => {
            let chosen = ModuleSettings {
                channel: match input.text("channel") {
                    "" => None,
                    id => Some(parse_number(id)?),
                },
                website: match input.text("website") {
                    "" => None,
                    text => Some(parse_website(text)?),
                },
            };
            // The module must exist, because IDs from a browser can be made up.
            find(module, modules)?;
            cx.guild.configure(&cx.actor, |settings| {
                settings.modules.insert(module.to_owned(), chosen);
                Ok(())
            })?;
            let cx = Context::new(cx.guild, cx.guild.settings(), cx.actor.clone());
            details(&cx, panel, module, modules).map(Reply::Show)
        }
        "list" => Ok(Reply::Show(list(cx, panel, modules))),
        "show" => {
            let chosen = input.values.first().map_or(module, String::as_str);
            details(cx, panel, chosen, modules).map(Reply::Show)
        }
        "on" | "off" => {
            let changed = panel.modules.set_enabled(module, action == "on");
            let modules = panel.modules.snapshot();
            if let (Ok(()), Ok(modules)) = (&changed, &modules) {
                panel.programs.prepare(modules);
            }
            let mut page = details(cx, panel, module, &modules)?;
            page.text = format!("{}\n\n{}", panel.changed(&changed), page.text);
            Ok(Reply::Show(page))
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn list(cx: &Context, panel: &Panel, modules: &Modules) -> View {
    let Ok(registry) = modules else {
        return View::new(panel.unavailable()).buttons(vec![home_button(cx)]);
    };
    let mut text = cx
        .t("**Module verwalten**", "**Manage modules**")
        .to_owned();
    text.push('\n');
    text.push_str(cx.t(
        "Neue Module installiert der Betreiber auf dem Gerät des Bots: `westmarch module`.",
        "The operator installs new modules on the device of the bot: `westmarch module`.",
    ));
    let options = registry.modules.values().map(|m| {
        let title = m.package.title(cx.lang());
        option(title, panel.state_name(m.state()), m.package.id.clone())
    });
    let options: Vec<_> = options.take(super::ui::MAX_ENTRIES).collect();
    let mut view = View::new(text);
    if !options.is_empty() {
        let label = cx.t("Modul wählen …", "Choose a module …");
        view = view.row(menu("wm:g:show:0", label, options));
    }
    view.buttons(vec![home_button(cx)])
}

fn find<'m>(id: &str, modules: &'m Modules) -> Result<&'m Installed> {
    let module = modules.as_ref().ok().and_then(|r| r.modules.get(id));
    module.ok_or_else(|| refusal("Modul nicht verfügbar.", "Module unavailable."))
}

/// Channel and website, as far as the module needs them.
fn chosen_settings(cx: &Context, package: &Package) -> String {
    let chosen = cx.settings.module(&package.id);
    let mut text = String::new();
    if package.permissions.contains(&Permission::Posts) {
        let channel = match chosen.channel {
            Some(id) => format!("<#{id}>"),
            None => cx.t("noch keiner gewählt", "none chosen yet").into(),
        };
        text = format!("\n\n{}: {channel}", cx.t("Kanal", "Channel"));
    }
    if package.permissions.contains(&Permission::Website) {
        let website = match chosen.website {
            Some(address) => format!("`{address}`"),
            None => cx.t("noch keine eingetragen", "none entered yet").into(),
        };
        text += &format!("\n\n{}: {website}", cx.t("Webseite", "Website"));
    }
    text
}

fn setup_form(cx: &Context, id: &str, modules: &Modules) -> Result<Form> {
    let package = &find(id, modules)?.package;
    let chosen = cx.settings.module(id);
    let mut fields = Vec::new();
    if package.permissions.contains(&Permission::Posts) {
        let current = chosen.channel.and_then(Id::new_checked);
        let mut channel = server_menu(
            "channel",
            cx.t("Kein Kanal", "No channel"),
            SelectMenuType::Channel,
            current.map(SelectDefaultValue::Channel),
        );
        channel.channel_types = Some(vec![ChannelType::GuildText]);
        channel.required = Some(false);
        let label = cx.t("Kanal für Beiträge", "Channel for posts");
        fields.push(field(label, "", channel));
    }
    if package.permissions.contains(&Permission::Website) {
        let current = chosen.website.unwrap_or_default();
        fields.push(field(
            cx.t("Webseite oder Datenbank", "Website or database"),
            cx.t(
                "Das Modul erreicht alles unter dieser Adresse, zum Beispiel https://example.org/api",
                "The module reaches everything below this address, for example https://example.org/api",
            ),
            line("website", current, false, 500),
        ));
    }
    if fields.is_empty() {
        return Err(refusal(
            "Bei diesem Modul gibt es nichts einzustellen.",
            "There is nothing to set for this module.",
        ));
    }
    Ok(Form {
        id: format!("wm:g:save:0:{id}"),
        title: cx.t("Modul einstellen", "Module settings").into(),
        fields,
    })
}

/// One module with everything it is allowed to do, before it is enabled.
pub fn details(cx: &Context, panel: &Panel, id: &str, modules: &Modules) -> Result<View> {
    let module = find(id, modules)?;
    let package = &module.package;
    let mut text = format!(
        "**{}** · {} · {}\n{}",
        package.title(cx.lang()),
        package.version,
        panel.state_name(module.state()),
        package.body(cx.lang())
    );
    if package.kind == Kind::Program {
        text.push_str("\n\n");
        text.push_str(cx.t(
            "Dieses Modul enthält eigenen Code. Es läuft abgeschottet und darf nur:",
            "This module contains own code. It runs in isolation and may only:",
        ));
        text.push_str(cx.t(
            "\n- eigene Seiten zeigen und eigene Daten speichern",
            "\n- show own pages and store own data",
        ));
        text.push_str(&package.permission_list(cx.lang()));
        text.push_str(&chosen_settings(cx, package));
    }
    let switch = match module.state() {
        ModuleState::Enabled => Some(("off", cx.t("Ausschalten", "Disable"), ButtonStyle::Danger)),
        ModuleState::Disabled => Some((
            "on",
            cx.t("Erlauben und einschalten", "Allow and enable"),
            ButtonStyle::Success,
        )),
        ModuleState::Incompatible => None,
    };
    let mut buttons = Vec::new();
    if let Some((action, label, style)) = switch {
        buttons.push(button(format!("wm:g:{action}:0:{id}"), label, style));
    }
    if package.has_settings() {
        let label = cx.t("Einstellen", "Settings");
        let id = format!("wm:g:setup:0:{id}");
        buttons.push(button(id, label, ButtonStyle::Primary));
    }
    let back = cx.t("Alle Module", "All modules");
    buttons.push(button("wm:g:list:0", back, ButtonStyle::Secondary));
    Ok(View::new(text).buttons(buttons))
}
