//! Pages for recipes and crafting.
use super::{
    characters::{chosen, home_button, unknown},
    economy::{character_field, optional_number, parse_stack, stack_text, state, switch, Order},
    ui::{
        button, field, line, menu, option, paragraph, parse_number, Context, Form, Input, Reply,
        View,
    },
};
use anyhow::Result;
use twilight_model::channel::message::component::{ButtonStyle, Component};
use westmarch_core::{
    crafting::Recipe,
    economy::{Good, Stack},
};

/// Buttons and forms, `wm:f:<action>:<recipe, item or page>:<rest>`.
pub fn handle(cx: &Context, action: &str, id: u64, rest: &str, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    // The core checks the permission for every change; this keeps useless
    // pages away from everyone else.
    let managing = matches!(action, "manage" | "recipe" | "new" | "edit");
    if managing && !cx.is_moderator() {
        let text = cx.t(
            "Das dürfen nur Moderatoren.",
            "Only moderators can do this.",
        );
        return Ok(Reply::Say(text.into()));
    }
    let managed = |recipe: Recipe| Ok(Reply::Show(recipe_page(cx, &recipe)?));
    match action {
        "list" => list(cx, usize::try_from(id)?).map(Reply::Show),
        "pick" => Ok(Reply::Show(details(cx, &guild.recipe(chosen(input)?)?)?)),
        "ask" => match character_field(cx)? {
            Some(character) => Ok(Reply::Ask(Form {
                id: format!("wm:f:preview:{id}"),
                title: cx.t("Wer stellt es her?", "Who crafts it?").into(),
                fields: vec![character],
            })),
            None => {
                let text = cx.t(
                    "Dafür brauchst du einen freigegebenen Charakter.",
                    "You need an approved character for this.",
                );
                Ok(Reply::Say(text.into()))
            }
        },
        "preview" => preview(cx, id, input.number("character")?).map(Reply::Show),
        "craft" => {
            let (revision, order) = rest.split_once(':').unwrap_or_default();
            let (order, quote) = Order::from_button(order)?;
            let character = order.character.unwrap_or(0);
            guild.craft(actor, id, parse_number(revision)?, character, quote)?;
            let mut view = list(cx, 0)?;
            let done = cx.t("✅ Die Herstellung läuft.", "✅ Crafting has begun.");
            view.text = format!("{done}\n\n{}", view.text);
            Ok(Reply::Show(view))
        }

        "manage" => manage(cx, usize::try_from(id)?).map(Reply::Show),
        "recipe" => managed(guild.recipe(chosen(input)?)?),
        // `id` is the item to be made.
        "new" => Ok(Reply::Ask(recipe_form(
            cx,
            format!("wm:f:create:{id}"),
            None,
        )?)),
        "create" => {
            let new = Recipe {
                id: 0,
                result: Stack {
                    good: Good::Item(id),
                    amount: 1,
                },
                ingredients: Vec::new(),
                hours: 0,
                min_level: None,
                active: true,
                revision: 0,
            };
            managed(guild.save_recipe(actor, read_recipe_form(cx, new, input)?)?)
        }
        "edit" => {
            let recipe = guild.recipe(id)?;
            let form = format!("wm:f:save:{id}");
            Ok(Reply::Ask(recipe_form(cx, form, Some(&recipe))?))
        }
        "save" => {
            let recipe = read_recipe_form(cx, guild.recipe(id)?, input)?;
            managed(guild.save_recipe(actor, recipe)?)
        }
        "switch" => {
            let mut recipe = guild.recipe(id)?;
            recipe.active = rest == "on";
            managed(guild.save_recipe(actor, recipe)?)
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn secondary(cx: &Context, id: &str, de: &str, en: &str) -> Component {
    button(id, cx.t(de, en), ButtonStyle::Secondary)
}

fn recipe_menu(cx: &Context, id: &str, recipes: &[Recipe]) -> Result<Option<Component>> {
    let mut options = Vec::new();
    for recipe in recipes {
        let about = duration(cx, recipe);
        let title = stack_text(cx, recipe.result)?;
        options.push(option(&title, &about, recipe.id.to_string()));
    }
    let placeholder = cx.t("Rezept öffnen …", "Open a recipe …");
    Ok((!options.is_empty()).then(|| menu(id, placeholder, options).into()))
}

fn duration(cx: &Context, recipe: &Recipe) -> String {
    match recipe.hours {
        0 => cx.t("sofort fertig", "ready at once").into(),
        hours => format!("{hours} {}", cx.t("Stunden", "hours")),
    }
}

fn list(cx: &Context, page: usize) -> Result<View> {
    let recipes = cx.guild.recipes(&cx.actor, false)?;
    let mut view = View::new(cx.t("**Herstellung**", "**Crafting**"));
    for job in cx.guild.crafting_jobs(&cx.actor)? {
        let (count, name, ready) = (job.result.amount, &job.name, job.ready);
        let label = cx.t("fertig", "ready");
        view.text
            .push_str(&format!("\n⏳ {count} × {name} · {label} <t:{ready}:R>"));
    }
    let (shown, mut buttons) = cx.page(&recipes, page, |p| format!("wm:f:list:{p}"));
    match recipe_menu(cx, "wm:f:pick:0", shown)? {
        Some(menu) => view = view.row(menu),
        None => view.text.push_str(cx.t(
            "\nNoch gibt es keine Rezepte.",
            "\nThere are no recipes yet.",
        )),
    }
    if cx.is_moderator() {
        let (de, en) = ("Rezepte verwalten", "Manage recipes");
        buttons.push(secondary(cx, "wm:f:manage:0", de, en));
    }
    buttons.push(home_button(cx));
    Ok(view.buttons(buttons))
}

fn recipe_text(cx: &Context, recipe: &Recipe) -> Result<String> {
    let mut text = format!(
        "**{}** · {}",
        stack_text(cx, recipe.result)?,
        duration(cx, recipe)
    );
    if let Some(level) = recipe.min_level {
        text.push_str(&format!(" · {} {level}", cx.t("ab Level", "from level")));
    }
    for ingredient in &recipe.ingredients {
        text.push_str(&format!("\n• {}", stack_text(cx, *ingredient)?));
    }
    Ok(text)
}

fn details(cx: &Context, recipe: &Recipe) -> Result<View> {
    Ok(View::new(recipe_text(cx, recipe)?).buttons(vec![
        button(
            format!("wm:f:ask:{}", recipe.id),
            cx.t("Herstellen", "Craft"),
            ButtonStyle::Success,
        ),
        secondary(cx, "wm:f:list:0", "Zurück", "Back"),
    ]))
}

fn preview(cx: &Context, id: u64, character: u64) -> Result<View> {
    let recipe = cx.guild.recipe(id)?;
    let name = cx.guild.own_character(&cx.actor, character)?.name;
    let quote = cx.guild.quote_crafting(&cx.actor, id, character)?;
    let order = Order {
        character: Some(character),
        count: 1,
    };
    let title = cx.t(
        "Diese Zutaten werden sofort verbraucht. Hergestellt wird für",
        "These ingredients are used up at once. Crafting for",
    );
    let text = format!("{title} **{name}**:\n\n{}", recipe_text(cx, &recipe)?);
    Ok(View::new(text).buttons(vec![
        button(
            format!(
                "wm:f:craft:{id}:{}:{}",
                recipe.revision,
                order.for_button(quote)
            ),
            cx.t("Bestätigen", "Confirm"),
            ButtonStyle::Success,
        ),
        secondary(cx, "wm:f:list:0", "Abbrechen", "Cancel"),
    ]))
}

fn manage(cx: &Context, page: usize) -> Result<View> {
    let recipes = cx.guild.recipes(&cx.actor, true)?;
    let mut view = View::new(cx.t(
        "**Rezepte verwalten**\nNeue Rezepte entstehen im Katalog des Shops beim fertigen Gegenstand.",
        "**Manage recipes**\nNew recipes are created in the shop catalogue at the finished item.",
    ));
    let (shown, mut buttons) = cx.page(&recipes, page, |p| format!("wm:f:manage:{p}"));
    if let Some(menu) = recipe_menu(cx, "wm:f:recipe:0", shown)? {
        view = view.row(menu);
    }
    buttons.push(secondary(cx, "wm:b:items:0", "Katalog", "Catalogue"));
    buttons.push(secondary(cx, "wm:f:list:0", "Zurück", "Back"));
    Ok(view.buttons(buttons))
}

fn recipe_page(cx: &Context, recipe: &Recipe) -> Result<View> {
    let (id, active) = (recipe.id, recipe.active);
    let text = format!("{}\n{}", state(cx, active), recipe_text(cx, recipe)?);
    Ok(View::new(text).buttons(vec![
        button(
            format!("wm:f:edit:{id}"),
            cx.t("Bearbeiten", "Edit"),
            ButtonStyle::Primary,
        ),
        switch(cx, &format!("wm:f:switch:{id}"), active),
        secondary(cx, "wm:f:manage:0", "Zurück", "Back"),
    ]))
}

fn recipe_form(cx: &Context, id: String, old: Option<&Recipe>) -> Result<Form> {
    let mut ingredients = String::new();
    for stack in old.iter().flat_map(|r| &r.ingredients) {
        ingredients.push_str(&typed_stack(cx, *stack)?);
        ingredients.push('\n');
    }
    let min = old.and_then(|r| r.min_level);
    Ok(Form {
        id,
        title: cx.t("Rezept", "Recipe").into(),
        fields: vec![
            field(
                cx.t("Hergestellte Anzahl", "Number made"),
                "",
                line(
                    "count",
                    old.map_or(1, |r| r.result.amount).to_string(),
                    true,
                    9,
                ),
            ),
            field(
                cx.t("Zutaten, eine je Zeile", "Ingredients, one per line"),
                cx.t(
                    "Zum Beispiel „2 Eisen“ oder „50 Gold“, mit genauem Namen",
                    "For example \"2 Iron\" or \"50 Gold\", with the exact name",
                ),
                paragraph("ingredients", ingredients, true, 1000),
            ),
            field(
                cx.t("Dauer in Stunden", "Duration in hours"),
                cx.t("0 = sofort fertig", "0 = ready at once"),
                line("hours", old.map_or(0, |r| r.hours).to_string(), true, 4),
            ),
            field(
                cx.t("Mindestlevel", "Minimum level"),
                cx.t("Leer lassen für keines", "Leave empty for none"),
                line(
                    "min",
                    min.map_or(String::new(), |level| level.to_string()),
                    false,
                    3,
                ),
            ),
        ],
    })
}

/// The way `parse_stack` understands it.
fn typed_stack(cx: &Context, stack: Stack) -> Result<String> {
    Ok(match stack.good {
        Good::Currency(id) => {
            let currency = cx.guild.currency(id)?;
            let amount = currency.format_number(stack.amount);
            format!("{amount} {}", currency.name)
        }
        Good::Item(id) => format!("{} {}", stack.amount, cx.guild.item(id)?.text.name),
        Good::Slot => String::new(),
    })
}

fn read_recipe_form(cx: &Context, old: Recipe, input: &Input) -> Result<Recipe> {
    let lines = input.text("ingredients").lines();
    let lines = lines.filter(|line| !line.trim().is_empty());
    let ingredients: Result<Vec<Stack>> = lines.map(|line| parse_stack(cx, line)).collect();
    Ok(Recipe {
        result: Stack {
            amount: input.number("count")?,
            ..old.result
        },
        ingredients: ingredients?,
        hours: input.number("hours")?,
        min_level: optional_number(input, "min")?,
        ..old
    })
}
