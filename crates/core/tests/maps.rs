//! World maps: what players may see, layers, pins, fog of war and deletion.
mod world;

use png::{ColorType, Encoder};
use std::{fs, fs::File, path::Path};
use westmarch_core::{
    guild::{Actor, Guild},
    maps::{Area, Map, MapSource, MapTarget, MapView, PinInfo, Point, Position},
    settings::Feature,
};
use world::{actor, admin, dm, refused, World};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];

/// A single-colored image as PNG.
fn image(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = Encoder::new(&mut file, width, height);
    encoder.set_color(ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    let pixels = color.repeat(width as usize * height as usize);
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    file
}

fn import(guild: &Guild, target: &MapTarget, file: Vec<u8>, dm_only: bool) -> Map {
    guild
        .import_map(&dm(), &MapSource::Upload(file), target, "Nordland", dm_only)
        .unwrap()
}

fn view(guild: &Guild, actor: &Actor, map: u64, position: Option<Position>) -> MapView {
    guild.map_view(actor, map, position, false).unwrap()
}

/// Color at a place of the drawn section.
fn color(view: &MapView, x: usize, y: usize) -> [u8; 3] {
    let mut decoder = jpeg_decoder::Decoder::new(view.jpeg.as_slice());
    let pixels = decoder.decode().unwrap();
    let start = (y * usize::from(decoder.info().unwrap().width) + x) * 3;
    pixels[start..start + 3].try_into().unwrap()
}

/// JPEG changes colors slightly.
fn is_similar(color: [u8; 3], expected: [u8; 4]) -> bool {
    let pairs = color.iter().zip(expected);
    pairs.into_iter().all(|(a, b)| a.abs_diff(b) < 12)
}

fn position(zoom: u8, x: u32, y: u32) -> Position {
    let center = Point { x, y };
    Position { zoom, center }
}

fn pin(title: &str, dm_only: bool, x: u32, y: u32) -> PinInfo {
    PinInfo {
        title: title.into(),
        body: String::new(),
        dm_only,
        place: Point { x, y },
    }
}

fn folders(world: &World) -> usize {
    let import = world.guild.map_import_folder().unwrap();
    fs::read_dir(import.parent().unwrap()).unwrap().count() - 1
}

#[test]
fn sections_stay_inside_the_map() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let map = import(guild, &MapTarget::Map, image(3000, 1000, RED), false);
    assert_eq!(map.image.levels, 3);

    let whole = view(guild, &actor(5), map.id, None);
    assert_eq!(whole.position.zoom, 2);
    let all = Area {
        left: 0,
        top: 0,
        right: 3000,
        bottom: 1000,
    };
    assert_eq!(whole.area, all);
    assert!(is_similar(color(&whole, 700, 200), RED));

    let corner = view(
        guild,
        &actor(5),
        map.id,
        Some(position(0, u32::MAX, u32::MAX)),
    );
    assert_eq!((corner.area.left, corner.area.top), (1976, 232));
    assert_eq!((corner.area.right, corner.area.bottom), (3000, 1000));
    // The corrected position leads to the same section again.
    let again = view(guild, &actor(5), map.id, Some(corner.position));
    assert_eq!(again.area, corner.area);
}

#[test]
fn players_never_receive_hidden_maps_layers_and_pins() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let player = actor(5);
    let map = import(guild, &MapTarget::Map, image(900, 700, RED), true).id;
    assert!(guild.maps(&player).unwrap().is_empty());
    let hidden = refused(guild.map_view(&player, map, None, false).map(|_| ()));
    assert!(hidden.contains("gibt es nicht"));
    assert_eq!(view(guild, &dm(), map, None).map.id, map);

    guild.change_map(&dm(), map, "Nordland", false).unwrap();
    let secret = import(guild, &MapTarget::LayerOf(map), image(900, 700, BLUE), true);
    let layer = secret.layers[0].image.id;
    guild
        .save_pin(&dm(), map, None, &pin("Falle", true, 10, 10))
        .unwrap();
    guild
        .save_pin(&dm(), map, None, &pin("Stadt", false, 20, 20))
        .unwrap();

    let seen = view(guild, &player, map, None);
    assert!(seen.map.layers.is_empty());
    assert_eq!(seen.pins.len(), 1);
    assert!(is_similar(color(&seen, 450, 350), RED));
    assert!(guild.map_pin(&player, 1).is_err());
    let seen = view(guild, &dm(), map, None);
    assert_eq!((seen.map.layers.len(), seen.pins.len()), (1, 2));
    assert!(is_similar(color(&seen, 450, 350), BLUE));
    // A DM can check the view of the players.
    let checked = guild.map_view(&dm(), map, None, true).unwrap();
    assert!(checked.map.layers.is_empty() && checked.pins.len() == 1);
    assert!(is_similar(color(&checked, 450, 350), RED));

    guild
        .change_layer(&dm(), map, layer, "Straßen", false)
        .unwrap();
    let seen = view(guild, &player, map, None);
    assert!(is_similar(color(&seen, 450, 350), BLUE));
}

#[test]
fn fog_hides_places_and_pins_on_every_zoom_level() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let player = actor(5);
    let map = import(guild, &MapTarget::Map, image(4000, 3000, RED), false).id;
    guild
        .save_pin(&dm(), map, None, &pin("Hort", false, 100, 100))
        .unwrap();
    guild
        .save_pin(&dm(), map, None, &pin("Tor", false, 3900, 2900))
        .unwrap();
    let pins = |actor: &Actor| view(guild, actor, map, None).pins.len();
    assert_eq!(pins(&player), 2);

    guild.switch_fog(&dm(), map, true).unwrap();
    let hidden = view(guild, &player, map, None);
    assert!(hidden.fog && hidden.pins.is_empty());
    for (x, y) in [(0, 0), (500, 375), (999, 749)] {
        assert!(!is_similar(color(&hidden, x, y), RED));
    }
    assert!(guild.map_pin(&player, 1).is_err());
    assert_eq!(pins(&dm()), 2);

    // Reveal the top left part of the section in the top left corner.
    let corner = position(0, 0, 0);
    guild.lift_fog(&dm(), map, corner, &[0, 99], true).unwrap();
    let seen = view(guild, &player, map, Some(corner));
    assert!(is_similar(color(&seen, 300, 200), RED));
    assert!(!is_similar(color(&seen, 500, 200), RED));
    assert_eq!(seen.pins.len(), 1);
    let whole = view(guild, &player, map, None);
    assert!(is_similar(color(&whole, 60, 50), RED));
    assert!(!is_similar(color(&whole, 120, 50), RED));

    // Hide it again; switching the fog off shows everything.
    guild.lift_fog(&dm(), map, corner, &[0], false).unwrap();
    assert_eq!(pins(&player), 0);
    guild.switch_fog(&dm(), map, false).unwrap();
    assert_eq!(pins(&player), 2);
}

#[test]
fn only_dms_change_maps_and_only_owners_delete_them() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let player = actor(5);
    let map = import(guild, &MapTarget::Map, image(80, 70, RED), false).id;
    let place = position(0, 0, 0);
    let upload = MapSource::Upload(image(80, 70, RED));
    let results = [
        guild
            .import_map(&player, &upload, &MapTarget::Map, "X", false)
            .map(|_| ()),
        guild.map_import_files(&player).map(|_| ()),
        guild.change_map(&player, map, "X", false).map(|_| ()),
        guild
            .save_pin(&player, map, None, &pin("X", false, 1, 1))
            .map(|_| ()),
        guild.switch_fog(&player, map, true),
        guild.lift_fog(&player, map, place, &[0], true),
        guild.delete_map(&player, map),
    ];
    for result in results {
        assert!(refused(result).contains("Dafür fehlt dir"));
    }

    let outside = guild.save_pin(&dm(), map, None, &pin("X", false, 80, 1));
    assert!(refused(outside).contains("außerhalb"));
    let small = MapSource::Upload(image(80, 69, CLEAR));
    let layer = guild.import_map(&dm(), &small, &MapTarget::LayerOf(map), "X", false);
    assert!(refused(layer).contains("80 × 70"));
    let broken = MapSource::Upload(b"no image".to_vec());
    let broken = guild.import_map(&dm(), &broken, &MapTarget::Map, "X", false);
    assert!(refused(broken).contains("PNG"));
    // Nothing of the refused images is left.
    assert_eq!(folders(&world), 1);

    let other_dm = Actor { user: 3, ..dm() };
    assert!(refused(guild.delete_map(&other_dm, map)).contains("Moderatoren"));
    let layered = import(guild, &MapTarget::LayerOf(map), image(80, 70, CLEAR), false);
    let second = import(guild, &MapTarget::LayerOf(map), image(80, 70, CLEAR), false);
    assert_eq!(folders(&world), 3);
    let first = layered.layers[0].image.id;
    let left = guild.delete_layer(&dm(), map, first).unwrap();
    assert_eq!(left.layers[0].image, second.layers[1].image);
    guild
        .save_pin(&dm(), map, None, &pin("X", false, 1, 1))
        .unwrap();
    guild.delete_map(&admin(), map).unwrap();
    assert_eq!(folders(&world), 0);
    assert!(guild.map_pin(&dm(), 1).is_err());

    world.configure(|s| {
        s.features.remove(&Feature::Maps);
    });
    let off = guild.import_map(&dm(), &upload, &MapTarget::Map, "X", false);
    assert!(refused(off).contains("ausgeschaltet"));
}

#[test]
fn files_from_the_folder_are_kept_unchanged() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let folder = guild.map_import_folder().unwrap();
    let content = image(100, 100, BLUE);
    fs::write(folder.join("Welt.PNG"), &content).unwrap();
    fs::write(folder.join("Notizen.txt"), "x").unwrap();
    fs::write(folder.parent().unwrap().join("geheim.png"), &content).unwrap();
    assert_eq!(guild.map_import_files(&dm()).unwrap(), ["Welt.PNG"]);
    let add = |name: &str| {
        let source = MapSource::Folder(name.into());
        guild.import_map(&dm(), &source, &MapTarget::Map, "Welt", false)
    };
    for wrong in ["../geheim.png", "Notizen.txt", "fehlt.png"] {
        assert!(refused(add(wrong)).contains("nicht mehr im Ordner"));
    }
    let map = add("Welt.PNG").unwrap();
    let stored = folder.parent().unwrap().join(map.image.id.to_string());
    assert_eq!(fs::read(stored.join("original.png")).unwrap(), content);
    assert!(guild.map_import_files(&dm()).unwrap().is_empty());
}

#[test]
fn interrupted_imports_are_cleaned_up() {
    let dir = tempfile::tempdir().unwrap();
    let maps = dir.path().join("maps");
    let create = |name: &str| {
        let folder: &Path = &maps.join(name);
        fs::create_dir_all(folder).unwrap();
        File::create(folder.join("0-0.png")).unwrap();
    };
    create("unfinished-abc");
    create("7");
    Guild::open(&dir.path().join("test.redb")).unwrap();
    assert!(!maps.join("unfinished-abc").exists());
    assert!(maps.join("7").exists());
}
