//! Pages for world maps: look around, add maps and layers, pins and fog.
use super::{
    beyond::is_discord_file,
    characters::{chosen, home_button, unknown},
    ui::{
        button, field, line, menu, multi_menu, note, option, paragraph, parse_number, Context,
        Form, Input, MapFile, NewMap, Reply, View, Work,
    },
};
use crate::download::fetch;
use anyhow::Result;
use reqwest::Url;
use twilight_model::channel::message::component::{Button, ButtonStyle, Component, SelectMenu};
use twilight_util::builder::message::FileUploadBuilder;
use westmarch_core::{
    guild::refusal,
    maps::{Layer, Map, MapSource, MapTarget, MapView, Pin, PinInfo, Point, Position},
};

/// Uploads are held in memory. Larger files belong into the import folder.
const MAX_UPLOAD: usize = 64 * 1024 * 1024;

/// Buttons, menus and forms, `wm:w:<action>:<map>:<rest>`.
///
/// Where a section is shown, the rest is `<zoom>:<x>:<y>`. The buttons for
/// moving contain the current section, not the next one; Discord refuses
/// messages with two equal IDs, which would happen at the edge of a map.
pub fn handle(cx: &Context, action: &str, id: u64, rest: &str, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let look = |position| Ok(Reply::Show(look(cx, id, position)?));
    let manage = |map: Map| Ok(Reply::Show(management(cx, &map)));
    match action {
        "list" => list(cx, usize::try_from(id)?).map(Reply::Show),
        "pick" => Ok(Reply::Show(self::look(cx, chosen(input)?, None)?)),
        "whole" => look(None),
        "view" => look(Some(read_position(rest)?)),
        "left" | "right" | "up" | "down" | "in" | "out" => {
            look(Some(next(cx, action, id, read_position(rest)?)?))
        }
        "check" => {
            let position = Some(read_position(rest)?);
            let view = guild.map_view(actor, id, position, true)?;
            Ok(Reply::Show(player_page(cx, view)))
        }

        "pin" => {
            let position = read_position(rest)?;
            let pin = guild.map_pin(actor, chosen(input)?)?;
            pin_page(cx, &pin, position.zoom).map(Reply::Show)
        }
        "ask-pin" => {
            let center = read_position(rest)?;
            Ok(Reply::Ask(pin_form(
                cx,
                id,
                0,
                center.zoom,
                None,
                center.center,
            )))
        }
        "edit-pin" => {
            let (pin, zoom) = two_numbers(rest)?;
            let pin = guild.map_pin(actor, pin)?;
            let place = pin.info.place;
            let form = pin_form(cx, id, pin.id, u8::try_from(zoom)?, Some(&pin), place);
            Ok(Reply::Ask(form))
        }
        "save-pin" => {
            let (pin, zoom) = two_numbers(rest)?;
            let existing = (pin > 0).then_some(pin);
            let pin = guild.save_pin(actor, id, existing, &read_pin_form(input)?)?;
            pin_page(cx, &pin, u8::try_from(zoom)?).map(Reply::Show)
        }
        "delete-pin" => {
            let (pin, zoom) = two_numbers(rest)?;
            let center = guild.delete_pin(actor, pin)?.info.place;
            let zoom = u8::try_from(zoom)?;
            look(Some(Position { zoom, center }))
        }

        "ask-fog" => {
            read_position(rest)?;
            Ok(Reply::Ask(fog_form(cx, id, rest)))
        }
        "fog" => {
            let position = read_position(rest)?;
            let parts: Vec<u8> = input
                .choices("parts")
                .iter()
                .map(|part| parse_number(part))
                .collect::<Result<_>>()?;
            match input.text("change") {
                "reveal" => guild.lift_fog(actor, id, position, &parts, true)?,
                "hide" => guild.lift_fog(actor, id, position, &parts, false)?,
                "off" => guild.switch_fog(actor, id, false)?,
                _ => guild.switch_fog(actor, id, true)?,
            }
            look(Some(position))
        }

        // For a new map, the number is 0.
        "new" => import_form(cx, id).map(Reply::Ask),
        "add" => read_import_form(cx, id, input).map(Reply::Work),
        "manage" => manage(guild.map(actor, id)?),
        "edit" => Ok(Reply::Ask(edit_form(cx, &guild.map(actor, id)?))),
        "save" => {
            let (title, dm_only) = (input.text("title"), is_dm_only(input));
            manage(guild.change_map(actor, id, title, dm_only)?)
        }
        "ask-delete" => Ok(Reply::Show(ask_delete(cx, &guild.map(actor, id)?))),
        "delete" => {
            guild.delete_map(actor, id)?;
            list(cx, 0).map(Reply::Show)
        }
        "layer" => {
            let (map, image) = (guild.map(actor, id)?, chosen(input)?);
            match map.layers.iter().find(|layer| layer.image.id == image) {
                Some(layer) => Ok(Reply::Ask(layer_form(cx, id, layer))),
                None => manage(map),
            }
        }
        "save-layer" => {
            let image = parse_number(rest)?;
            if input.text("visibility") == "delete" {
                return manage(guild.delete_layer(actor, id, image)?);
            }
            let (title, dm_only) = (input.text("title"), is_dm_only(input));
            manage(guild.change_layer(actor, id, image, title, dm_only)?)
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn secondary(cx: &Context, id: String, de: &str, en: &str) -> Component {
    button(id, cx.t(de, en), ButtonStyle::Secondary)
}

fn is_dm(cx: &Context) -> bool {
    cx.actor.is_dm(&cx.settings)
}

fn read_position(text: &str) -> Result<Position> {
    let mut parts = text.splitn(3, ':');
    let mut next = || parts.next().unwrap_or_default();
    Ok(Position {
        zoom: parse_number(next())?,
        center: Point {
            x: parse_number(next())?,
            y: parse_number(next())?,
        },
    })
}

fn write_position(position: Position) -> String {
    let Point { x, y } = position.center;
    format!("{}:{x}:{y}", position.zoom)
}

fn two_numbers(text: &str) -> Result<(u64, u64)> {
    let (first, second) = text.split_once(':').unwrap_or((text, ""));
    Ok((parse_number(first)?, parse_number(second)?))
}

fn list(cx: &Context, page: usize) -> Result<View> {
    let maps = cx.guild.maps(&cx.actor)?;
    let mut view = View::new(cx.t("**Karten**", "**Maps**"));
    let (shown, mut buttons) = cx.page(&maps, page, |p| format!("wm:w:list:{p}"));
    let options: Vec<_> = shown
        .iter()
        .map(|map| {
            let hidden = if map.dm_only {
                cx.t(" · nur DMs", " · DMs only")
            } else {
                ""
            };
            option(
                &map.title,
                &format!("{}{hidden}", size(map)),
                map.id.to_string(),
            )
        })
        .collect();
    if options.is_empty() {
        let empty = cx.t("\nNoch gibt es keine Karten.", "\nThere are no maps yet.");
        view.text.push_str(empty);
    } else {
        let placeholder = cx.t("Karte öffnen …", "Open a map …");
        view = view.row(menu("wm:w:pick:0", placeholder, options));
    }
    if is_dm(cx) {
        buttons.push(button(
            "wm:w:new:0",
            cx.t("Neue Karte", "New map"),
            ButtonStyle::Primary,
        ));
    }
    buttons.push(home_button(cx));
    Ok(view.buttons(buttons))
}

fn size(map: &Map) -> String {
    format!("{} × {}", map.image.width, map.image.height)
}

/// The section after pressing a button for moving or zooming.
fn next(cx: &Context, action: &str, map: u64, now: Position) -> Result<Position> {
    let image = cx.guild.map(&cx.actor, map)?.image;
    // A bit more than half a section, so that something familiar stays visible.
    let step = |pixels: u32| (pixels * 3 / 5) << now.zoom.min(image.levels - 1);
    let (step_x, step_y) = (step(1024), step(768));
    let Position { zoom, center } = now;
    let Point { x, y } = center;
    let (zoom, x, y) = match action {
        "left" => (zoom, x.saturating_sub(step_x), y),
        "right" => (zoom, x.saturating_add(step_x), y),
        "up" => (zoom, x, y.saturating_sub(step_y)),
        "down" => (zoom, x, y.saturating_add(step_y)),
        "in" => (zoom.saturating_sub(1), x, y),
        _ => (zoom.saturating_add(1), x, y),
    };
    let center = Point { x, y };
    Ok(Position { zoom, center })
}

fn look(cx: &Context, map: u64, position: Option<Position>) -> Result<View> {
    let view = cx.guild.map_view(&cx.actor, map, position, false)?;
    let text = String::new();
    Ok(map_page(cx, view, text, Vec::new()))
}

/// Headline, picture, pins and buttons. `about` describes a chosen pin.
fn map_page(cx: &Context, view: MapView, about: String, mut extra: Vec<Component>) -> View {
    let (id, image) = (view.map.id, view.map.image);
    let place = write_position(view.position);
    let title = view.map.title.clone();
    let mut text = format!("**{title}** · {}", zoom_name(cx, view.position.zoom));
    text.push_str(&about);

    let moving = |action: &str, label: &str, possible: bool| {
        Component::Button(Button {
            disabled: !possible,
            custom_id: Some(format!("wm:w:{action}:{id}:{place}")),
            emoji: None,
            id: None,
            label: Some(label.into()),
            sku_id: None,
            style: ButtonStyle::Secondary,
            url: None,
        })
    };
    let area = view.area;
    let directions = vec![
        moving("left", "◀", area.left > 0),
        moving("up", "▲", area.top > 0),
        moving("down", "▼", area.bottom < image.height),
        moving("right", "▶", area.right < image.width),
    ];
    let zoom = view.position.zoom;
    let mut tools = vec![
        moving("in", "➕", zoom > 0),
        moving("out", "➖", zoom + 1 < image.levels),
        secondary(cx, format!("wm:w:whole:{id}"), "Ganze Karte", "Whole map"),
        secondary(cx, "wm:w:list:0".into(), "Alle Karten", "All maps"),
    ];
    if is_dm(cx) {
        tools.push(secondary(
            cx,
            format!("wm:w:manage:{id}"),
            "Verwalten",
            "Manage",
        ));
        extra.push(button(
            format!("wm:w:ask-pin:{id}:{place}"),
            cx.t("Markierung setzen", "Set a marker"),
            ButtonStyle::Primary,
        ));
        extra.push(secondary(
            cx,
            format!("wm:w:ask-fog:{id}:{place}"),
            "Nebel",
            "Fog",
        ));
        let check = format!("wm:w:check:{id}:{place}");
        extra.push(secondary(cx, check, "Spieleransicht", "Player view"));
    }

    let options: Vec<_> = (1..)
        .zip(&view.pins)
        .map(|(number, pin)| {
            let label = format!("{number}. {}", pin.info.title);
            let hidden = if pin.info.dm_only {
                cx.t("Nur für DMs", "DMs only")
            } else {
                ""
            };
            option(&label, hidden, pin.id.to_string())
        })
        .collect();
    let mut page = View::new(text).picture(view.jpeg, &title);
    if !options.is_empty() {
        let placeholder = cx.t("Markierungen im Bild …", "Markers in the picture …");
        page = page.row(menu(
            &format!("wm:w:pin:{id}:{place}"),
            placeholder,
            options,
        ));
    }
    page.buttons(directions).buttons(tools).buttons(extra)
}

fn zoom_name(cx: &Context, zoom: u8) -> String {
    match zoom {
        0 => cx.t("Originalgröße", "original size").into(),
        _ => format!("1:{}", 1u32 << zoom),
    }
}

/// What players see, for DMs who want to be sure.
fn player_page(cx: &Context, view: MapView) -> View {
    let mut text = cx
        .t(
            "**So sehen Spieler diesen Ausschnitt.**",
            "**This is how players see this section.**",
        )
        .to_owned();
    if view.map.dm_only {
        text.push_str(cx.t(
            "\nDie ganze Karte ist aber noch verborgen.",
            "\nBut the whole map is still hidden.",
        ));
    }
    for (number, pin) in (1..).zip(&view.pins) {
        text.push_str(&format!("\n{number}. {}", pin.info.title));
    }
    let back = format!(
        "wm:w:view:{}:{}",
        view.map.id,
        write_position(view.position)
    );
    View::new(text)
        .picture(view.jpeg, &view.map.title)
        .buttons(vec![secondary(cx, back, "Zurück", "Back")])
}

fn pin_page(cx: &Context, pin: &Pin, zoom: u8) -> Result<View> {
    let center = pin.info.place;
    let position = Position { zoom, center };
    let view = cx
        .guild
        .map_view(&cx.actor, pin.map, Some(position), false)?;
    let mut about = format!("\n### {}", pin.info.title);
    if !pin.info.body.is_empty() {
        about.push_str(&format!("\n{}", pin.info.body));
    }
    let mut buttons = Vec::new();
    if is_dm(cx) {
        let rest = format!("{}:{}:{}", pin.map, pin.id, view.position.zoom);
        let edit = format!("wm:w:edit-pin:{rest}");
        buttons.push(secondary(cx, edit, "Ändern", "Change"));
        buttons.push(button(
            format!("wm:w:delete-pin:{rest}"),
            cx.t("Löschen", "Delete"),
            ButtonStyle::Danger,
        ));
    }
    Ok(map_page(cx, view, about, buttons))
}

/// Who may see something. Without a choice, only DMs.
fn visibility(cx: &Context, dm_only: Option<bool>) -> SelectMenu {
    let mut everyone = option(cx.t("Alle", "Everyone"), "", "all");
    let mut dms = option(cx.t("Nur DMs", "DMs only"), "", "dms");
    everyone.default = dm_only == Some(false);
    dms.default = dm_only == Some(true);
    menu("visibility", "…", vec![everyone, dms])
}

/// Without a valid choice, rather show too little than too much.
fn is_dm_only(input: &Input) -> bool {
    input.text("visibility") != "all"
}

fn title_field(cx: &Context, title: &str) -> Component {
    field(cx.t("Titel", "Title"), "", line("title", title, true, 80))
}

fn visibility_field(cx: &Context, dm_only: Option<bool>) -> Component {
    field(
        cx.t("Sichtbar für", "Visible to"),
        "",
        visibility(cx, dm_only),
    )
}

fn pin_form(cx: &Context, map: u64, id: u64, zoom: u8, old: Option<&Pin>, place: Point) -> Form {
    let info = old.map(|pin| &pin.info);
    Form {
        id: format!("wm:w:save-pin:{map}:{id}:{zoom}"),
        title: cx.t("Markierung", "Marker").into(),
        fields: vec![
            title_field(cx, info.map_or("", |i| &i.title)),
            field(
                cx.t("Beschreibung", "Description"),
                "",
                paragraph("body", info.map_or("", |i| &i.body), false, 1000),
            ),
            visibility_field(cx, info.map(|i| i.dm_only)),
            field(
                cx.t(
                    "Stelle in Pixeln (von links, von oben)",
                    "Place in pixels (left, top)",
                ),
                cx.t(
                    "Vorgeschlagen ist die Mitte des Bildes",
                    "The suggestion is the middle of the picture",
                ),
                line("place", format!("{}, {}", place.x, place.y), true, 20),
            ),
        ],
    }
}

fn read_pin_form(input: &Input) -> Result<PinInfo> {
    let place = input.text("place");
    let (x, y) = place.split_once([',', ';']).unwrap_or((place, ""));
    Ok(PinInfo {
        title: input.text("title").into(),
        body: input.text("body").into(),
        dm_only: is_dm_only(input),
        place: Point {
            x: parse_number(x)?,
            y: parse_number(y)?,
        },
    })
}

fn fog_form(cx: &Context, map: u64, place: &str) -> Form {
    let changes = [
        ("reveal", "Aufdecken", "Reveal"),
        ("hide", "Verdecken", "Hide"),
        ("on", "Nebel nur einschalten", "Only switch the fog on"),
        ("off", "Nebel ausschalten", "Switch the fog off"),
    ];
    let changes = changes.map(|(id, de, en)| option(cx.t(de, en), "", id));
    let parts = [
        ("Oben links", "Top left"),
        ("Oben Mitte", "Top middle"),
        ("Oben rechts", "Top right"),
        ("Mitte links", "Middle left"),
        ("Mitte", "Middle"),
        ("Mitte rechts", "Middle right"),
        ("Unten links", "Bottom left"),
        ("Unten Mitte", "Bottom middle"),
        ("Unten rechts", "Bottom right"),
    ];
    let mut options = Vec::new();
    for (number, (de, en)) in (0..).zip(parts) {
        let mut part = option(cx.t(de, en), "", i32::to_string(&number));
        part.default = true;
        options.push(part);
    }
    let mut parts = multi_menu("parts", "…", options, 9);
    parts.required = Some(false);
    Form {
        id: format!("wm:w:fog:{map}:{place}"),
        title: cx.t("Nebel des Krieges", "Fog of war").into(),
        fields: vec![
            field(
                cx.t("Was soll geschehen?", "What should happen?"),
                cx.t(
                    "Beim ersten Einschalten ist die ganze Karte verdeckt",
                    "The whole map is hidden when switched on for the first time",
                ),
                menu("change", "…", changes.to_vec()),
            ),
            field(
                cx.t(
                    "Teile des gezeigten Ausschnitts",
                    "Parts of the shown section",
                ),
                cx.t(
                    "Nur für Aufdecken und Verdecken",
                    "Only for revealing and hiding",
                ),
                parts,
            ),
        ],
    }
}

/// For a new map, or a layer of the given map.
fn import_form(cx: &Context, map: u64) -> Result<Form> {
    let files = cx.guild.map_import_files(&cx.actor)?;
    let mut hint = cx
        .t(
            "PNG-Datei hochladen. Größere Dateien vorher in den Ordner `maps/import` im Datenverzeichnis des Bots legen und hier auswählen.",
            "Upload a PNG file. Put larger files into the folder `maps/import` in the data directory of the bot first and choose them here.",
        )
        .to_owned();
    if map > 0 {
        let size = size(&cx.guild.map(&cx.actor, map)?);
        hint.push_str(cx.t(
            "\nDie Ebene muss genau so groß sein wie die Karte: ",
            "\nThe layer must have exactly the size of the map: ",
        ));
        hint.push_str(&size);
    }
    let mut fields = vec![
        note(hint),
        title_field(cx, ""),
        visibility_field(cx, None),
        field(
            cx.t("Hochladen", "Upload"),
            "",
            FileUploadBuilder::new("file")
                .required(false)
                .max_values(1)
                .build(),
        ),
    ];
    let options: Vec<_> = files
        .iter()
        // Discord allows 100 characters.
        .filter(|name| name.chars().count() <= 100)
        .take(super::ui::MAX_ENTRIES)
        .map(|name| option(name, "", name.clone()))
        .collect();
    if !options.is_empty() {
        let mut files = menu("name", "…", options);
        files.required = Some(false);
        fields.push(field(
            cx.t(
                "Oder eine Datei aus dem Ordner",
                "Or a file from the folder",
            ),
            "",
            files,
        ));
    }
    Ok(Form {
        id: format!("wm:w:add:{map}"),
        title: match map {
            0 => cx.t("Neue Karte", "New map"),
            _ => cx.t("Neue Ebene", "New layer"),
        }
        .into(),
        fields,
    })
}

fn read_import_form(cx: &Context, map: u64, input: &Input) -> Result<Work> {
    // Checked again when the image is ready; this only avoids useless work.
    if !is_dm(cx) {
        return Err(refusal(
            "Karten bearbeiten nur DMs.",
            "Only DMs can edit maps.",
        ));
    }
    let file = match (&input.file, input.text("name")) {
        (Some(address), _) => MapFile::Upload(address.clone()),
        (None, "") => {
            return Err(refusal(
                "Bitte eine Datei hochladen oder auswählen.",
                "Please upload or choose a file.",
            ))
        }
        (None, name) => MapFile::Folder(name.into()),
    };
    let new = NewMap {
        target: match map {
            0 => MapTarget::Map,
            _ => MapTarget::LayerOf(map),
        },
        title: input.text("title").into(),
        dm_only: is_dm_only(input),
    };
    Ok(Work::Map(file, new))
}

/// Get the file, which can come from the internet.
pub async fn load(file: MapFile) -> Result<MapSource> {
    let address = match file {
        MapFile::Folder(name) => return Ok(MapSource::Folder(name)),
        MapFile::Upload(address) => address,
    };
    let content = fetch(Url::parse(&address)?, is_discord_file, MAX_UPLOAD).await;
    content.map(MapSource::Upload).map_err(|_| {
        refusal(
            "Die Datei ist nicht lesbar oder größer als 64 MiB.",
            "The file cannot be read or is larger than 64 MiB.",
        )
    })
}

/// Continue after loading the file.
pub fn add(cx: &Context, new: &NewMap, source: &MapSource) -> Result<View> {
    let guild = cx.guild;
    let map = guild.import_map(&cx.actor, source, &new.target, &new.title, new.dm_only)?;
    look(cx, map.id, None)
}

fn management(cx: &Context, map: &Map) -> View {
    let id = map.id;
    let audience = |dm_only| {
        if dm_only {
            cx.t("nur DMs", "DMs only")
        } else {
            cx.t("alle", "everyone")
        }
    };
    let mut text = format!(
        "**{}**\n{} · {}: {}",
        map.title,
        size(map),
        cx.t("sichtbar für", "visible to"),
        audience(map.dm_only)
    );
    if !map.layers.is_empty() {
        text.push_str(cx.t("\n\n**Ebenen**", "\n\n**Layers**"));
    }
    let mut options = Vec::new();
    for layer in &map.layers {
        let seen_by = audience(layer.dm_only);
        text.push_str(&format!("\n• {} · {seen_by}", layer.title));
        options.push(option(&layer.title, seen_by, layer.image.id.to_string()));
    }
    let mut view = View::new(text);
    if !options.is_empty() {
        let placeholder = cx.t("Ebene ändern …", "Change a layer …");
        view = view.row(menu(&format!("wm:w:layer:{id}"), placeholder, options));
    }
    view.buttons(vec![
        button(
            format!("wm:w:edit:{id}"),
            cx.t("Bearbeiten", "Edit"),
            ButtonStyle::Primary,
        ),
        secondary(cx, format!("wm:w:new:{id}"), "Neue Ebene", "New layer"),
        button(
            format!("wm:w:ask-delete:{id}"),
            cx.t("Löschen", "Delete"),
            ButtonStyle::Danger,
        ),
        secondary(cx, format!("wm:w:whole:{id}"), "Zurück", "Back"),
    ])
}

fn edit_form(cx: &Context, map: &Map) -> Form {
    Form {
        id: format!("wm:w:save:{}", map.id),
        title: cx.t("Karte", "Map").into(),
        fields: vec![
            title_field(cx, &map.title),
            visibility_field(cx, Some(map.dm_only)),
        ],
    }
}

fn layer_form(cx: &Context, map: u64, layer: &Layer) -> Form {
    let mut choices = visibility(cx, Some(layer.dm_only));
    let delete = option(cx.t("Ebene löschen", "Delete the layer"), "", "delete");
    choices.options.get_or_insert_default().push(delete);
    Form {
        id: format!("wm:w:save-layer:{map}:{}", layer.image.id),
        title: cx.t("Ebene", "Layer").into(),
        fields: vec![
            title_field(cx, &layer.title),
            field(cx.t("Sichtbar für", "Visible to"), "", choices),
        ],
    }
}

fn ask_delete(cx: &Context, map: &Map) -> View {
    let question = cx.t(
        "wirklich löschen? Bilder, Ebenen und Markierungen sind dann endgültig weg.",
        "Really delete? Images, layers and markers will be gone for good.",
    );
    View::new(format!("**{}**: {question}", map.title)).buttons(vec![
        button(
            format!("wm:w:delete:{}", map.id),
            cx.t("Endgültig löschen", "Delete for good"),
            ButtonStyle::Danger,
        ),
        secondary(cx, format!("wm:w:manage:{}", map.id), "Zurück", "Back"),
    ])
}
