//! World maps: layers, pins, fog of war, and drawing the visible section.
//! The images themselves are handled in `tiles`.
use crate::{
    guild::{refusal, require, require_feature, require_right, text, Actor, Guild},
    settings::{load, Feature, Right, Settings},
    store::{Read, Record, WriteTx},
    tiles::{self, mix, Canvas, MapImage},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Largest section shown at once, in pixels.
const VIEW: (u32, u32) = (1024, 768);
/// Side of the squares for maps that are moved freely.
pub const MAP_SQUARE: u32 = 512;
/// The fog is lifted in squares of this many original pixels.
///
/// NOTE: Must stay at least as large as the area behind one pixel of the
/// smallest zoom level (`tiles::MAX_SIDE`). Only then does no pixel mix hidden
/// and visible places.
pub const FOG_CELL: u32 = 64;
/// Discord menus show at most 25 entries.
pub const MAX_PINS_IN_VIEW: usize = 25;
const MAX_LAYERS: usize = 10;

const BACKGROUND: [u8; 3] = [32, 34, 37];
const FOG: [u8; 3] = [58, 62, 70];
/// DMs see through the fog, but notice where it is.
const DM_FOG_OPACITY: u8 = 150;
const JPEG_QUALITY: u8 = 85;

/// Large files are placed here, because Discord limits uploads.
const IMPORT_FOLDER: &str = "import";
const UNFINISHED: &str = "unfinished-";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Map {
    pub id: u64,
    pub title: String,
    /// Hidden from players completely.
    pub dm_only: bool,
    pub by: u64,
    pub image: MapImage,
    /// Drawn on top of the map, in this order.
    pub layers: Vec<Layer>,
}

/// A second image of the same size, usually mostly transparent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    pub title: String,
    pub dm_only: bool,
    pub image: MapImage,
}

impl Record for Map {
    const KIND: &'static str = "map";
    fn id(&self) -> u64 {
        self.id
    }
}

/// Position in original pixels, so it stays valid for every zoom level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinInfo {
    pub title: String,
    #[serde(default)]
    pub body: String,
    pub dm_only: bool,
    pub place: Point,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub id: u64,
    pub map: u64,
    pub by: u64,
    pub info: PinInfo,
}

impl Record for Pin {
    const KIND: &'static str = "map-pin";
    fn id(&self) -> u64 {
        self.id
    }
}

/// Which squares of a map players may see.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fog {
    pub map: u64,
    /// A switched off fog remembers what was already revealed.
    pub on: bool,
    /// Squares per row.
    columns: u32,
    /// One bit per square, row by row. Set means revealed.
    #[serde(with = "hex::serde")]
    revealed: Vec<u8>,
}

impl Record for Fog {
    const KIND: &'static str = "map-fog";
    fn id(&self) -> u64 {
        self.map
    }
}

impl Fog {
    fn new(map: &Map) -> Self {
        let columns = map.image.width.div_ceil(FOG_CELL);
        let rows = map.image.height.div_ceil(FOG_CELL);
        Self {
            map: map.id,
            on: false,
            columns,
            revealed: vec![0; (columns as usize * rows as usize).div_ceil(8)],
        }
    }

    /// Byte and bit of the square that contains a place.
    fn bit(&self, column: u32, row: u32) -> (usize, u8) {
        let square = row as usize * self.columns as usize + column as usize;
        (square / 8, 1 << (square % 8))
    }

    fn is_revealed(&self, place: Point) -> bool {
        let (byte, bit) = self.bit(place.x / FOG_CELL, place.y / FOG_CELL);
        self.revealed.get(byte).is_some_and(|b| b & bit != 0)
    }

    /// Reveal or hide all squares that the area touches.
    fn set(&mut self, area: &Area, revealed: bool) {
        for row in area.top / FOG_CELL..area.bottom.div_ceil(FOG_CELL) {
            for column in area.left / FOG_CELL..area.right.div_ceil(FOG_CELL) {
                let (byte, bit) = self.bit(column, row);
                if let Some(byte) = self.revealed.get_mut(byte) {
                    *byte = if revealed { *byte | bit } else { *byte & !bit };
                }
            }
        }
    }
}

/// Original pixels; right and bottom do not belong to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Area {
    /// One of 3 x 3 equal parts, counted from the top left.
    fn ninth(self, part: u8) -> Self {
        let (column, row) = (u32::from(part % 3), u32::from(part / 3));
        let cut = |start: u32, end: u32, thirds: u32| start + (end - start) * thirds / 3;
        Self {
            left: cut(self.left, self.right, column),
            top: cut(self.top, self.bottom, row),
            right: cut(self.left, self.right, column + 1),
            bottom: cut(self.top, self.bottom, row + 1),
        }
    }

    fn contains(&self, place: Point) -> bool {
        (self.left..self.right).contains(&place.x) && (self.top..self.bottom).contains(&place.y)
    }
}

/// What part of a map to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// 0 shows the original pixels, every further step halves the size.
    pub zoom: u8,
    pub center: Point,
}

pub struct MapView {
    /// Contains only the layers the viewer may know about.
    pub map: Map,
    /// Corrected, so that the section does not leave the map.
    pub position: Position,
    pub area: Area,
    /// Numbered in the image from 1 in this order.
    pub pins: Vec<Pin>,
    pub fog: bool,
    pub jpeg: Vec<u8>,
}

/// Where a new image comes from.
pub enum MapSource {
    /// Name of a file in the import folder.
    Folder(String),
    /// Content of an uploaded file.
    Upload(Vec<u8>),
}

/// What a new image becomes.
#[derive(Clone, Debug)]
pub enum MapTarget {
    Map,
    LayerOf(u64),
}

/// Remove what an interrupted import has left behind.
///
/// NOTE: Finished folders without a record are kept on purpose. They appear
/// when someone restores an older database.
pub(crate) fn remove_unfinished(maps: &Path) {
    for entry in fs::read_dir(maps).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(UNFINISHED) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn missing() -> anyhow::Error {
    refusal("Diese Karte gibt es nicht.", "This map does not exist.")
}

/// Hidden maps look like missing ones, and hidden layers are left out.
fn find(tx: &impl Read, id: u64, dm: bool) -> Result<Map> {
    let mut map: Map = tx.find(id)?.ok_or_else(missing)?;
    require_visible(&map, dm)?;
    map.layers.retain(|layer| dm || !layer.dm_only);
    Ok(map)
}

fn require_visible(map: &Map, dm: bool) -> Result<()> {
    if map.dm_only && !dm {
        return Err(missing());
    }
    Ok(())
}

fn find_fog(tx: &impl Read, map: u64) -> Result<Option<Fog>> {
    Ok(tx.find::<Fog>(map)?.filter(|fog| fog.on))
}

/// NOTE: The only rule for showing pins. A pin in the fog is a secret too.
fn is_pin_visible(pin: &Pin, fog: Option<&Fog>, dm: bool) -> bool {
    dm || (!pin.info.dm_only && fog.is_none_or(|fog| fog.is_revealed(pin.info.place)))
}

fn visible_pins(tx: &impl Read, map: u64, fog: Option<&Fog>, dm: bool) -> Result<Vec<Pin>> {
    let mut pins: Vec<Pin> = tx.all()?;
    pins.retain(|pin| pin.map == map && is_pin_visible(pin, fog, dm));
    Ok(pins)
}

fn find_pin(tx: &impl Read, id: u64, dm: bool) -> Result<Pin> {
    let missing = || {
        refusal(
            "Diese Markierung gibt es nicht.",
            "This marker does not exist.",
        )
    };
    let pin: Pin = tx.find(id)?.ok_or_else(missing)?;
    find(tx, pin.map, dm)?;
    let fog = find_fog(tx, pin.map)?;
    if is_pin_visible(&pin, fog.as_ref(), dm) {
        Ok(pin)
    } else {
        Err(missing())
    }
}

fn require_editor(actor: &Actor, settings: &Settings) -> Result<()> {
    require_feature(settings, Feature::Maps)?;
    require_right(actor, settings, Right::EditMaps)
}

/// Whoever edits maps has to see what is hidden from players.
fn sees_hidden(actor: &Actor, settings: &Settings) -> bool {
    actor.is_dm(settings) || actor.may(settings, Right::EditMaps)
}

/// Common frame of all changes by DMs.
fn manage<T>(
    guild: &Guild,
    actor: &Actor,
    change: impl FnOnce(&mut WriteTx, &Settings) -> Result<T>,
) -> Result<T> {
    guild.db.write(|tx| {
        let settings = load(tx)?;
        require_editor(actor, &settings)?;
        change(tx, &settings)
    })
}

fn check_title(title: &str) -> Result<String> {
    text(title, 80, "Titel", "Title")
}

impl Guild {
    /// All maps the person may see, by title.
    pub fn maps(&self, actor: &Actor) -> Result<Vec<Map>> {
        let dm = sees_hidden(actor, &self.settings());
        let mut maps: Vec<Map> = self.db.read(Read::all)?;
        maps.retain(|map| dm || !map.dm_only);
        maps.sort_by_key(|map| map.title.to_lowercase());
        Ok(maps)
    }

    pub fn map(&self, actor: &Actor, id: u64) -> Result<Map> {
        let dm = sees_hidden(actor, &self.settings());
        self.db.read(|tx| find(tx, id, dm))
    }

    pub fn map_pin(&self, actor: &Actor, id: u64) -> Result<Pin> {
        let dm = sees_hidden(actor, &self.settings());
        self.db.read(|tx| find_pin(tx, id, dm))
    }

    /// Draw a section of a map; without a position, the whole map.
    ///
    /// `as_player` lets DMs check what players see.
    pub fn map_view(
        &self,
        actor: &Actor,
        id: u64,
        position: Option<Position>,
        as_player: bool,
    ) -> Result<MapView> {
        let may_see_all = sees_hidden(actor, &self.settings());
        let dm = may_see_all && !as_player;
        let (map, fog, mut pins) = self.db.read(|tx| {
            let mut map = find(tx, id, may_see_all)?;
            map.layers.retain(|layer| dm || !layer.dm_only);
            let fog = find_fog(tx, id)?;
            let pins = visible_pins(tx, id, fog.as_ref(), dm)?;
            Ok((map, fog, pins))
        })?;
        let (position, area, mut canvas) = section(&map.image, position);
        pins.retain(|pin| area.contains(pin.info.place));
        pins.truncate(MAX_PINS_IN_VIEW);

        self.draw_map(&mut canvas, &map, fog.as_ref(), position.zoom, dm)?;
        for (number, pin) in (1..).zip(&pins) {
            draw_pin(&mut canvas, pin, position.zoom, number);
        }
        Ok(MapView {
            map,
            position,
            area,
            pins,
            fog: fog.is_some(),
            jpeg: to_jpeg(&canvas)?,
        })
    }

    /// A map with everything the person may see on it, without a picture.
    pub fn map_with_pins(&self, actor: &Actor, id: u64) -> Result<(Map, Vec<Pin>)> {
        let dm = sees_hidden(actor, &self.settings());
        self.db.read(|tx| {
            let map = find(tx, id, dm)?;
            let fog = find_fog(tx, id)?;
            Ok((map, visible_pins(tx, id, fog.as_ref(), dm)?))
        })
    }

    /// A square of a zoom level as JPEG, for maps that are moved freely.
    /// Squares are counted from the top left and have `MAP_SQUARE` pixels.
    pub fn map_square(
        &self,
        actor: &Actor,
        id: u64,
        zoom: u8,
        column: u32,
        row: u32,
    ) -> Result<Vec<u8>> {
        let settings = self.settings();
        require_feature(&settings, Feature::Maps)?;
        let dm = sees_hidden(actor, &settings);
        let (map, fog) = self
            .db
            .read(|tx| Ok((find(tx, id, dm)?, find_fog(tx, id)?)))?;
        let outside = || {
            refusal(
                "Diese Stelle liegt außerhalb der Karte.",
                "This place is outside the map.",
            )
        };
        if zoom >= map.image.levels {
            return Err(outside());
        }
        let (width, height) = map.image.size(zoom);
        let start = |index: u32, size: u32| {
            let start = index.checked_mul(MAP_SQUARE).filter(|start| *start < size);
            start.ok_or_else(outside)
        };
        let (left, top) = (start(column, width)?, start(row, height)?);
        let (columns, rows) = (MAP_SQUARE.min(width - left), MAP_SQUARE.min(height - top));
        let mut canvas = Canvas::new(left, top, columns, rows, BACKGROUND);
        self.draw_map(&mut canvas, &map, fog.as_ref(), zoom, dm)?;
        to_jpeg(&canvas)
    }

    /// NOTE: `map` must contain only the layers the viewer may see.
    fn draw_map(
        &self,
        canvas: &mut Canvas,
        map: &Map,
        fog: Option<&Fog>,
        zoom: u8,
        dm: bool,
    ) -> Result<()> {
        let images = std::iter::once(&map.image).chain(map.layers.iter().map(|l| &l.image));
        for image in images {
            canvas.draw(&self.image_folder(image), image, zoom)?;
        }
        if let Some(fog) = fog {
            let opacity = if dm { DM_FOG_OPACITY } else { u8::MAX };
            draw_fog(canvas, fog, zoom, opacity);
        }
        Ok(())
    }

    fn image_folder(&self, image: &MapImage) -> PathBuf {
        self.map_folder.join(image.id.to_string())
    }

    /// Where to put large files. Created on demand.
    pub fn map_import_folder(&self) -> Result<PathBuf> {
        let folder = self.map_folder.join(IMPORT_FOLDER);
        fs::create_dir_all(&folder).context("Cannot create the folder for maps")?;
        Ok(folder)
    }

    /// PNG files waiting in the import folder, by name.
    pub fn map_import_files(&self, actor: &Actor) -> Result<Vec<String>> {
        require_editor(actor, &self.settings())?;
        let mut files = Vec::new();
        for entry in fs::read_dir(self.map_import_folder()?)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let is_png = Path::new(&name)
                .extension()
                .is_some_and(|end| end.eq_ignore_ascii_case("png"));
            // `file_type` does not follow links to files elsewhere.
            if is_png && entry.file_type()?.is_file() {
                files.push(name);
            }
        }
        files.sort();
        Ok(files)
    }

    /// Add a map, or a layer to an existing one. Takes seconds to minutes for
    /// very large images. A file from the import folder is moved to the map.
    pub fn import_map(
        &self,
        actor: &Actor,
        source: &MapSource,
        target: &MapTarget,
        title: &str,
        dm_only: bool,
    ) -> Result<Map> {
        // Refuse before the long work what would be refused after it.
        let settings = self.settings();
        require_editor(actor, &settings)?;
        let title = check_title(title)?;
        if let MapTarget::LayerOf(id) = target {
            self.map(actor, *id)?;
        }
        let _one_at_a_time = self.map_import.try_lock().map_err(|_| {
            refusal(
                "Gerade wird schon eine Karte vorbereitet. Bitte gleich noch einmal versuchen.",
                "Another map is being prepared right now. Please try again in a moment.",
            )
        })?;

        let import_folder = self.map_import_folder()?;
        let folder = tempfile::Builder::new()
            .prefix(UNFINISHED)
            .tempdir_in(&self.map_folder)?;
        let file = match source {
            // NOTE: Only listed names are accepted, never paths from outside.
            MapSource::Folder(name) => {
                require(
                    self.map_import_files(actor)?.contains(name),
                    "Diese Datei liegt nicht mehr im Ordner.",
                    "This file is no longer in the folder.",
                )?;
                import_folder.join(name)
            }
            MapSource::Upload(content) => {
                let file = folder.path().join("upload.png");
                fs::write(&file, content)?;
                file
            }
        };
        let image = tiles::import(&file, folder.path(), VIEW)?;

        manage(self, actor, |tx, _| {
            let image = MapImage {
                id: self.free_image_id(tx)?,
                ..image
            };
            let map = match target {
                MapTarget::Map => Map {
                    id: tx.next_id::<Map>()?,
                    title,
                    dm_only,
                    by: actor.user,
                    image,
                    layers: Vec::new(),
                },
                MapTarget::LayerOf(id) => add_layer(find(tx, *id, true)?, title, dm_only, image)?,
            };
            tx.save(&map)?;
            // Last, because moving files cannot be undone by the database.
            tiles::keep_original(&file, folder.path())?;
            fs::rename(folder.path(), self.image_folder(&image))
                .context("Cannot move the finished map")?;
            Ok(map)
        })
    }

    /// Skips numbers whose folder is left over from a newer database.
    fn free_image_id(&self, tx: &mut WriteTx) -> Result<u64> {
        loop {
            let id = tx.next_id::<ImageNumber>()?;
            if !self.map_folder.join(id.to_string()).exists() {
                return Ok(id);
            }
        }
    }

    pub fn change_map(&self, actor: &Actor, id: u64, title: &str, dm_only: bool) -> Result<Map> {
        manage(self, actor, |tx, _| {
            let mut map = find(tx, id, true)?;
            map.title = check_title(title)?;
            map.dm_only = dm_only;
            tx.save(&map)?;
            Ok(map)
        })
    }

    /// Delete a map with its layers, pins and images.
    pub fn delete_map(&self, actor: &Actor, id: u64) -> Result<()> {
        let map = manage(self, actor, |tx, settings| {
            let map = find(tx, id, true)?;
            require(
                map.by == actor.user || actor.is_moderator(settings),
                "Löschen dürfen nur Moderatoren und wer die Karte angelegt hat.",
                "Only moderators and the person who added the map can delete it.",
            )?;
            for pin in tx.all::<Pin>()?.iter().filter(|pin| pin.map == id) {
                tx.delete::<Pin>(pin.id)?;
            }
            tx.delete::<Fog>(id)?;
            tx.delete::<Map>(id)?;
            Ok(map)
        })?;
        self.remove_image(&map.image);
        for layer in &map.layers {
            self.remove_image(&layer.image);
        }
        Ok(())
    }

    /// `image` is the number of the layer's image.
    pub fn change_layer(
        &self,
        actor: &Actor,
        map: u64,
        image: u64,
        title: &str,
        dm_only: bool,
    ) -> Result<Map> {
        manage(self, actor, |tx, _| {
            let mut map = find(tx, map, true)?;
            let layer = map.layers.iter_mut().find(|l| l.image.id == image);
            let layer = layer.ok_or_else(missing_layer)?;
            layer.title = check_title(title)?;
            layer.dm_only = dm_only;
            tx.save(&map)?;
            Ok(map)
        })
    }

    pub fn delete_layer(&self, actor: &Actor, map: u64, image: u64) -> Result<Map> {
        let (map, layer) = manage(self, actor, |tx, _| {
            let mut map = find(tx, map, true)?;
            let position = map.layers.iter().position(|l| l.image.id == image);
            let layer = map.layers.remove(position.ok_or_else(missing_layer)?);
            tx.save(&map)?;
            Ok((map, layer))
        })?;
        self.remove_image(&layer.image);
        Ok(map)
    }

    /// The record is already gone, so leftover files only cost space.
    fn remove_image(&self, image: &MapImage) {
        if fs::remove_dir_all(self.image_folder(image)).is_err() {
            eprintln!("Could not delete the images of a removed map.");
        }
    }

    /// Set a pin, or change an existing one.
    pub fn save_pin(
        &self,
        actor: &Actor,
        map: u64,
        existing: Option<u64>,
        info: &PinInfo,
    ) -> Result<Pin> {
        manage(self, actor, |tx, _| {
            let map = find(tx, map, true)?;
            require(
                info.place.x < map.image.width && info.place.y < map.image.height,
                "Diese Stelle liegt außerhalb der Karte.",
                "This place is outside the map.",
            )?;
            let body = match info.body.trim() {
                "" => String::new(),
                body => text(body, 1000, "Text", "Text")?,
            };
            let info = PinInfo {
                title: check_title(&info.title)?,
                body,
                ..info.clone()
            };
            let pin = match existing {
                Some(id) => Pin {
                    info,
                    ..find_pin(tx, id, true)?
                },
                None => Pin {
                    id: tx.next_id::<Pin>()?,
                    map: map.id,
                    by: actor.user,
                    info,
                },
            };
            require(
                pin.map == map.id,
                "Diese Markierung gehört zu einer anderen Karte.",
                "This marker belongs to another map.",
            )?;
            tx.save(&pin)?;
            Ok(pin)
        })
    }

    pub fn delete_pin(&self, actor: &Actor, id: u64) -> Result<Pin> {
        manage(self, actor, |tx, _| {
            let pin = find_pin(tx, id, true)?;
            tx.delete::<Pin>(id)?;
            Ok(pin)
        })
    }

    /// Switch the fog of war on or off. At first, everything is hidden.
    pub fn switch_fog(&self, actor: &Actor, map: u64, on: bool) -> Result<()> {
        change_fog(self, actor, map, |fog, _| fog.on = on)
    }

    /// Reveal or hide parts of the section at `position`, from 0 (top left) to
    /// 8 (bottom right). Also switches the fog on.
    pub fn lift_fog(
        &self,
        actor: &Actor,
        map: u64,
        position: Position,
        parts: &[u8],
        revealed: bool,
    ) -> Result<()> {
        change_fog(self, actor, map, |fog, map| {
            fog.on = true;
            let (_, area, _) = section(&map.image, Some(position));
            for part in parts.iter().filter(|part| **part < 9) {
                fog.set(&area.ninth(*part), revealed);
            }
        })
    }
}

/// Numbers for image folders. Never stored itself.
#[derive(Serialize, Deserialize)]
struct ImageNumber;

impl Record for ImageNumber {
    const KIND: &'static str = "map-image";
    fn id(&self) -> u64 {
        0
    }
}

fn missing_layer() -> anyhow::Error {
    refusal("Diese Ebene gibt es nicht.", "This layer does not exist.")
}

fn add_layer(mut map: Map, title: String, dm_only: bool, image: MapImage) -> Result<Map> {
    let expected = (map.image.width, map.image.height);
    if (image.width, image.height) != expected {
        let (width, height) = expected;
        return Err(refusal(
            format!("Eine Ebene muss so groß sein wie die Karte: {width} × {height} Pixel."),
            format!("A layer must have the size of the map: {width} × {height} pixels."),
        ));
    }
    require(
        map.layers.len() < MAX_LAYERS,
        "Eine Karte kann höchstens 10 Ebenen haben.",
        "A map can have at most 10 layers.",
    )?;
    map.layers.push(Layer {
        title,
        dm_only,
        image,
    });
    Ok(map)
}

fn change_fog(
    guild: &Guild,
    actor: &Actor,
    map: u64,
    change: impl FnOnce(&mut Fog, &Map),
) -> Result<()> {
    manage(guild, actor, |tx, _| {
        let map = find(tx, map, true)?;
        let mut fog = tx.find(map.id)?.unwrap_or_else(|| Fog::new(&map));
        change(&mut fog, &map);
        tx.save(&fog)
    })
}

/// Find the section of a level around a point and prepare its canvas.
fn section(image: &MapImage, wanted: Option<Position>) -> (Position, Area, Canvas) {
    let wanted = wanted.unwrap_or(Position {
        zoom: u8::MAX,
        center: Point { x: 0, y: 0 },
    });
    let zoom = wanted.zoom.min(image.levels - 1);
    let (width, height) = image.size(zoom);
    // Start and length of the section, and its middle, in one direction.
    let place = |center: u32, original: u32, size: u32, view: u32| {
        let length = view.min(size);
        let center = center.min(original - 1) >> zoom;
        let start = center.saturating_sub(length / 2).min(size - length);
        (start, length, (start + length / 2) << zoom)
    };
    let (left, columns, x) = place(wanted.center.x, image.width, width, VIEW.0);
    let (top, rows, y) = place(wanted.center.y, image.height, height, VIEW.1);
    let area = Area {
        left: left << zoom,
        top: top << zoom,
        right: ((left + columns) << zoom).min(image.width),
        bottom: ((top + rows) << zoom).min(image.height),
    };
    let center = Point {
        x: x.min(image.width - 1),
        y: y.min(image.height - 1),
    };
    let canvas = Canvas::new(left, top, columns, rows, BACKGROUND);
    (Position { zoom, center }, area, canvas)
}

/// NOTE: This changes the pixels before they leave the program. Hidden places
/// are never sent and only covered on the other side.
fn draw_fog(canvas: &mut Canvas, fog: &Fog, zoom: u8, opacity: u8) {
    // Every square covers the same number of pixels, at least one.
    let square = (FOG_CELL >> zoom).max(1);
    let columns = canvas.left..canvas.left + canvas.width;
    for y in canvas.top..canvas.top + canvas.height {
        let mut start = columns.start;
        while start < columns.end {
            let end = ((start / square + 1) * square).min(columns.end);
            let place = Point {
                x: start << zoom,
                y: y << zoom,
            };
            if !fog.is_revealed(place) {
                for pixel in canvas.row(&(start..end), y).as_chunks_mut::<3>().0 {
                    for (color, fog) in pixel.iter_mut().zip(FOG) {
                        *color = mix(*color, fog, opacity);
                    }
                }
            }
            start = end;
        }
    }
}

const PIN_RADIUS: i64 = 15;
const PIN_BORDER: i64 = 12;
const PIN_COLOR: [u8; 3] = [200, 30, 40];
const DM_PIN_COLOR: [u8; 3] = [110, 50, 190];
const WHITE: [u8; 3] = [255; 3];
/// Size of one dot of a digit.
const DOT: i64 = 3;
/// Digits as 3 x 5 dots, every number is one row.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// A round marker with a number.
fn draw_pin(canvas: &mut Canvas, pin: &Pin, zoom: u8, number: usize) {
    let center_x = i64::from(pin.info.place.x >> zoom);
    let center_y = i64::from(pin.info.place.y >> zoom);
    let color = if pin.info.dm_only {
        DM_PIN_COLOR
    } else {
        PIN_COLOR
    };
    let digits: Vec<usize> = match number {
        0..=9 => vec![number],
        _ => vec![number / 10 % 10, number % 10],
    };
    // Every digit is three dots wide, with one dot between two of them.
    let width = if digits.len() == 1 { 3 } else { 7 } * DOT;
    let is_digit = |x: i64, y: i64| {
        let (x, y) = (x + width / 2, y + 5 * DOT / 2);
        if x < 0 || y < 0 || x >= width || y >= 5 * DOT {
            return false;
        }
        let (column, row) = (x / DOT, y / DOT);
        let (Ok(digit), Ok(row)) = (usize::try_from(column / 4), usize::try_from(row)) else {
            return false;
        };
        column % 4 < 3 && DIGITS[digits[digit]][row] & (0b100 >> (column % 4)) != 0
    };
    for y in -PIN_RADIUS..=PIN_RADIUS {
        for x in -PIN_RADIUS..=PIN_RADIUS {
            let distance = x * x + y * y;
            if distance > PIN_RADIUS * PIN_RADIUS {
                continue;
            }
            let border = distance > PIN_BORDER * PIN_BORDER;
            let color = if border || is_digit(x, y) {
                WHITE
            } else {
                color
            };
            set_pixel(canvas, center_x + x, center_y + y, color);
        }
    }
}

/// Ignores everything outside the canvas.
fn set_pixel(canvas: &mut Canvas, x: i64, y: i64, color: [u8; 3]) {
    let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
        return;
    };
    let columns = canvas.left..canvas.left + canvas.width;
    let rows = canvas.top..canvas.top + canvas.height;
    if columns.contains(&x) && rows.contains(&y) {
        canvas.row(&(x..x + 1), y).copy_from_slice(&color);
    }
}

fn to_jpeg(canvas: &Canvas) -> Result<Vec<u8>> {
    let mut jpeg = Vec::new();
    let (width, height) = (u16::try_from(canvas.width)?, u16::try_from(canvas.height)?);
    jpeg_encoder::Encoder::new(&mut jpeg, JPEG_QUALITY).encode(
        &canvas.pixels,
        width,
        height,
        jpeg_encoder::ColorType::Rgb,
    )?;
    Ok(jpeg)
}
