//! Map images on disk: exact tiles of the original plus smaller zoom levels.
//!
//! Everything works row by row. Even a map with a billion pixels never has to
//! fit into memory; only the tiles that are being written are open.
//!
//! A folder contains:
//! - `original.png`: the unchanged file
//! - `<level>/<row>-<column>.png`: level 0 has the original pixels, every
//!   further level half the width and height of the one before
//! - `tiles.json`: position and checksum of every tile
use crate::guild::refusal;
use anyhow::{bail, Context, Result};
use png::{
    BitDepth, ColorType, Compression, Decoder, Encoder, Info, StreamWriter, Transformations,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    ops::Range,
    path::Path,
};

/// Longest side. NOTE: Together with the size of a view this ensures that a
/// pixel of the smallest level covers at most 64 original pixels per side,
/// which is one cell of the fog of war (see `maps::FOG_CELL`).
pub const MAX_SIDE: u32 = 49_152;
/// Protects the disk against tiny files that unpack to enormous images.
const MAX_PIXELS: u64 = 1_000_000_000;

const ORIGINAL_TILE: u32 = 2048;
/// Original pixels that two neighbouring tiles have in common.
const OVERLAP: u32 = 64;
/// Smaller levels are only looked at. Small tiles without overlap make that
/// faster, because fewer invisible pixels are unpacked.
const PREVIEW_TILE: u32 = 512;

const ORIGINAL_FILE: &str = "original.png";
pub(crate) const MANIFEST: &str = "tiles.json";

/// Size and tiling of an image. NOTE: Part of the database; existing images
/// keep their values when the constants above change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapImage {
    /// Also the name of the folder.
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub levels: u8,
    pub tile: u32,
    pub overlap: u32,
    pub preview_tile: u32,
}

impl MapImage {
    /// `fit` is the size that the smallest level must not exceed.
    fn new(width: u32, height: u32, fit: (u32, u32)) -> Self {
        let mut image = Self {
            id: 0,
            width,
            height,
            levels: 1,
            tile: ORIGINAL_TILE,
            overlap: OVERLAP,
            preview_tile: PREVIEW_TILE,
        };
        loop {
            let (width, height) = image.size(image.levels - 1);
            if width <= fit.0 && height <= fit.1 {
                return image;
            }
            image.levels += 1;
        }
    }

    /// Width and height in pixels of a level.
    pub fn size(&self, level: u8) -> (u32, u32) {
        let scale = 1 << level;
        (self.width.div_ceil(scale), self.height.div_ceil(scale))
    }

    /// How columns and rows of a level are divided.
    fn axes(&self, level: u8) -> (Axis, Axis) {
        let (tile, padding) = match level {
            0 => (self.tile, self.overlap / 2),
            _ => (self.preview_tile, 0),
        };
        let axis = |size| Axis {
            size,
            tile,
            padding,
        };
        let (width, height) = self.size(level);
        (axis(width), axis(height))
    }
}

/// Division of one direction into tiles. All ranges are pixels of the level,
/// counted from the top left; the end does not belong to the range.
#[derive(Clone, Copy, Debug)]
struct Axis {
    size: u32,
    tile: u32,
    padding: u32,
}

impl Axis {
    fn count(self) -> u32 {
        self.size.div_ceil(self.tile)
    }

    /// The part a tile is responsible for. Cores never overlap.
    fn core(self, index: u32) -> Range<u32> {
        let start = index * self.tile;
        start..(start + self.tile).min(self.size)
    }

    /// What the file contains: the core plus some pixels of the neighbours.
    fn file(self, index: u32) -> Range<u32> {
        let core = self.core(index);
        core.start.saturating_sub(self.padding)..(core.end + self.padding).min(self.size)
    }
}

/// Position and checksum of one tile. All coordinates are original pixels, in
/// the order left, top, right, bottom.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct TileRecord {
    level: u8,
    row: u32,
    column: u32,
    core: [u32; 4],
    file: [u32; 4],
    /// Pixels of the tile file.
    width: u32,
    height: u32,
    path: String,
    sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    width: u32,
    height: u32,
    tiles: Vec<TileRecord>,
}

fn unreadable<E>(_: E) -> anyhow::Error {
    refusal(
        "Die Datei ist kein lesbares PNG-Bild.",
        "The file is not a readable PNG image.",
    )
}

type Reader = png::Reader<BufReader<File>>;

fn open(path: &Path, transformations: Transformations) -> Result<Reader> {
    let file = File::open(path).context("Cannot open a map image")?;
    let mut decoder = Decoder::new(BufReader::new(file));
    decoder.set_transformations(transformations);
    decoder.read_info().map_err(unreadable)
}

/// Rows with 8 bits per color and transparency, for looking at them.
fn open_for_display(path: &Path) -> Result<Reader> {
    open(path, Transformations::ALPHA | Transformations::STRIP_16)
}

/// The next row as red, green, blue and opacity.
fn next_display_row(reader: &mut Reader, row: &mut Vec<u8>) -> Result<()> {
    let gray = reader.output_color_type().0 == ColorType::GrayscaleAlpha;
    let next = reader.next_row().map_err(unreadable)?;
    let next = next.context("A map image is incomplete")?;
    row.clear();
    if gray {
        let (pixels, _) = next.data().as_chunks();
        row.extend(
            pixels
                .iter()
                .flat_map(|[gray, alpha]| [*gray, *gray, *gray, *alpha]),
        );
    } else {
        row.extend_from_slice(next.data());
    }
    Ok(())
}

/// Divide a PNG file into tiles in an existing folder.
pub(crate) fn import(source: &Path, folder: &Path, fit: (u32, u32)) -> Result<MapImage> {
    let mut reader = open(source, Transformations::IDENTITY)?;
    let info = reader.info();
    if info.interlaced {
        return Err(refusal(
            "Bitte das Bild ohne „Interlacing“ als PNG speichern.",
            "Please save the image as PNG without interlacing.",
        ));
    }
    let pixels = u64::from(info.width) * u64::from(info.height);
    if info.width.max(info.height) > MAX_SIDE || pixels > MAX_PIXELS {
        return Err(refusal(
            format!("Das Bild ist zu groß: höchstens {MAX_SIDE} Pixel je Seite und eine Milliarde insgesamt."),
            format!("The image is too large: at most {MAX_SIDE} pixels per side and one billion in total."),
        ));
    }
    let image = MapImage::new(info.width, info.height, fit);

    let mut originals = TileWriter::new(folder, &image, 0, tile_header(info))?;
    while let Some(row) = reader.next_row().map_err(unreadable)? {
        originals.push(row.data())?;
    }
    let mut tiles = originals.finish()?;
    tiles.append(&mut write_previews(source, folder, &image)?);

    let manifest = Manifest {
        width: image.width,
        height: image.height,
        tiles,
    };
    let manifest = serde_json::to_vec_pretty(&manifest)?;
    crate::config::atomic_write(&folder.join(MANIFEST), &manifest)?;
    Ok(image)
}

/// Put the unchanged file next to its tiles.
pub(crate) fn keep_original(source: &Path, folder: &Path) -> Result<()> {
    fs::rename(source, folder.join(ORIGINAL_FILE)).context("Cannot move the original map image")
}

/// Everything that decides about the meaning of the pixels: color type,
/// palette, transparency and color profile. Texts and animations stay behind.
fn tile_header(info: &Info<'static>) -> Info<'static> {
    let mut header = info.clone();
    header.frame_control = None;
    header.animation_control = None;
    header.exif_metadata = None;
    header.uncompressed_latin1_text.clear();
    header.compressed_latin1_text.clear();
    header.utf8_text.clear();
    // NOTE: PNG files always store the transparent color with 16 bits per
    // value. The library shortens it when reading, but not back when writing;
    // without this, the transparency would be lost.
    let is_color = matches!(info.color_type, ColorType::Grayscale | ColorType::Rgb);
    if is_color && info.bit_depth != BitDepth::Sixteen {
        let long = |short: &[u8]| {
            short
                .iter()
                .flat_map(|value| [0, *value])
                .collect::<Vec<_>>()
        };
        header.trns = info.trns.as_deref().map(|short| long(short).into());
    }
    header
}

/// Writes the tiles of one level while the rows come in.
struct TileWriter<'a> {
    folder: &'a Path,
    image: &'a MapImage,
    level: u8,
    header: Info<'static>,
    columns: Axis,
    rows: Axis,
    /// Rows of pixels received so far.
    received: u32,
    /// Next row of tiles to begin with.
    next: u32,
    /// Because of the overlap, two rows of tiles can be open at once.
    open: VecDeque<TileRow>,
    done: Vec<TileRecord>,
}

struct TileRow {
    index: u32,
    tiles: Vec<StreamWriter<'static, BufWriter<File>>>,
}

fn tile_path(level: u8, row: u32, column: u32) -> String {
    format!("{level}/{row}-{column}.png")
}

impl<'a> TileWriter<'a> {
    fn new(
        folder: &'a Path,
        image: &'a MapImage,
        level: u8,
        header: Info<'static>,
    ) -> Result<Self> {
        fs::create_dir(folder.join(level.to_string()))?;
        let (columns, rows) = image.axes(level);
        Ok(Self {
            folder,
            image,
            level,
            header,
            columns,
            rows,
            received: 0,
            next: 0,
            open: VecDeque::new(),
            done: Vec::new(),
        })
    }

    /// Take the next row of pixels of the whole level.
    fn push(&mut self, pixels: &[u8]) -> Result<()> {
        if self.next < self.rows.count() && self.rows.file(self.next).start == self.received {
            self.begin_row()?;
        }
        let bits = self.header.bits_per_pixel();
        // NOTE: Exact also for images with less than 8 bits per pixel, because
        // tile sizes and overlap are multiples of 16. Only the right edge of
        // the image can end within a byte.
        let byte = |pixel: u32| (pixel as usize * bits).div_ceil(8);
        for row in &mut self.open {
            for (column, tile) in (0..).zip(&mut row.tiles) {
                let range = self.columns.file(column);
                tile.write_all(&pixels[byte(range.start)..byte(range.end)])?;
            }
        }
        self.received += 1;
        // At the bottom edge, two rows of tiles can end together.
        while let Some(row) = self
            .open
            .pop_front_if(|row| self.rows.file(row.index).end == self.received)
        {
            self.finish_row(row)?;
        }
        Ok(())
    }

    fn begin_row(&mut self) -> Result<()> {
        let index = self.next;
        let rows = self.rows.file(index);
        let mut tiles = Vec::new();
        for column in 0..self.columns.count() {
            let columns = self.columns.file(column);
            let mut header = self.header.clone();
            header.width = columns.end - columns.start;
            header.height = rows.end - rows.start;
            let path = self.folder.join(tile_path(self.level, index, column));
            let mut encoder = Encoder::with_info(BufWriter::new(File::create_new(path)?), header)?;
            encoder.set_compression(Compression::Fast);
            tiles.push(encoder.write_header()?.into_stream_writer()?);
        }
        self.open.push_back(TileRow { index, tiles });
        self.next += 1;
        Ok(())
    }

    fn finish_row(&mut self, TileRow { index: row, tiles }: TileRow) -> Result<()> {
        let bounds = |columns: Range<u32>, rows: Range<u32>| {
            let original = |pixel: u32, size: u32| (pixel << self.level).min(size);
            let (width, height) = (self.image.width, self.image.height);
            [
                original(columns.start, width),
                original(rows.start, height),
                original(columns.end, width),
                original(rows.end, height),
            ]
        };
        for (column, tile) in (0..).zip(tiles) {
            tile.finish()?;
            let path = tile_path(self.level, row, column);
            // The map is only announced once its tiles are safely on the disk.
            let file = File::options().write(true).open(self.folder.join(&path))?;
            file.sync_all()?;
            let (columns, rows) = (self.columns.file(column), self.rows.file(row));
            self.done.push(TileRecord {
                level: self.level,
                row,
                column,
                core: bounds(self.columns.core(column), self.rows.core(row)),
                width: columns.end - columns.start,
                height: rows.end - rows.start,
                file: bounds(columns, rows),
                sha256: checksum(&self.folder.join(&path))?,
                path,
            });
        }
        Ok(())
    }

    fn finish(self) -> Result<Vec<TileRecord>> {
        if self.received != self.rows.size {
            return Err(unreadable(()));
        }
        Ok(self.done)
    }
}

fn checksum(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(hex::encode(hash.finalize()))
}

/// Write all levels after the first one in a single pass over the file.
fn write_previews(source: &Path, folder: &Path, image: &MapImage) -> Result<Vec<TileRecord>> {
    let mut header = Info::with_size(0, 0);
    header.color_type = ColorType::Rgba;
    // Built from the smallest level up, because each one feeds the next.
    let mut largest = None;
    for level in (1..image.levels).rev() {
        largest = Some(Box::new(Preview {
            tiles: TileWriter::new(folder, image, level, header.clone())?,
            waiting: None,
            smaller: largest,
        }));
    }
    let Some(mut largest) = largest else {
        return Ok(Vec::new());
    };
    let mut reader = open_for_display(source)?;
    for _ in 0..image.height {
        let mut row = Vec::new();
        next_display_row(&mut reader, &mut row)?;
        largest.push(row)?;
    }
    largest.finish()
}

/// One smaller level. Two rows of the level before it become one.
struct Preview<'a> {
    tiles: TileWriter<'a>,
    waiting: Option<Vec<u8>>,
    smaller: Option<Box<Preview<'a>>>,
}

impl Preview<'_> {
    fn push(&mut self, row: Vec<u8>) -> Result<()> {
        match self.waiting.take() {
            Some(above) => self.write(&above, &row),
            None => {
                self.waiting = Some(row);
                Ok(())
            }
        }
    }

    fn write(&mut self, above: &[u8], below: &[u8]) -> Result<()> {
        let row = halve(above, below);
        self.tiles.push(&row)?;
        match &mut self.smaller {
            Some(smaller) => smaller.push(row),
            None => Ok(()),
        }
    }

    fn finish(mut self) -> Result<Vec<TileRecord>> {
        // The last row of an odd height stands alone.
        if let Some(last) = self.waiting.take() {
            self.write(&last, &last)?;
        }
        let mut tiles = self.tiles.finish()?;
        if let Some(smaller) = self.smaller {
            tiles.append(&mut smaller.finish()?);
        }
        Ok(tiles)
    }
}

/// Average blocks of 2 x 2 pixels.
fn halve(above: &[u8], below: &[u8]) -> Vec<u8> {
    let blocks = above.chunks(8).zip(below.chunks(8));
    let mut row = Vec::with_capacity(above.len() / 2 + 4);
    for (above, below) in blocks {
        // Weighted by opacity. Otherwise the invisible color of transparent
        // pixels would leave a dark border around everything.
        let (mut color, mut opacity, mut pixels) = ([0u32; 3], 0u32, 0u32);
        for pixel in above
            .as_chunks::<4>()
            .0
            .iter()
            .chain(below.as_chunks::<4>().0)
        {
            let weight = u32::from(pixel[3]);
            for (sum, value) in color.iter_mut().zip(pixel) {
                *sum += u32::from(*value) * weight;
            }
            opacity += weight;
            pixels += 1;
        }
        let average = |sum: u32, weight: u32| {
            let rounded = (sum + weight / 2).checked_div(weight).unwrap_or(0);
            u8::try_from(rounded).unwrap_or(u8::MAX)
        };
        row.extend(color.map(|sum| average(sum, opacity)));
        row.push(average(opacity, pixels));
    }
    row
}

/// A section of a level, drawn in memory. Red, green and blue per pixel.
pub(crate) struct Canvas {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Canvas {
    pub fn new(left: u32, top: u32, width: u32, height: u32, color: [u8; 3]) -> Self {
        Self {
            left,
            top,
            width,
            height,
            pixels: color.repeat(width as usize * height as usize),
        }
    }

    /// Pixels of one row, by the coordinates of the level.
    pub fn row(&mut self, columns: &Range<u32>, row: u32) -> &mut [u8] {
        let start = (row - self.top) as usize * self.width as usize;
        let byte = |column: u32| (start + (column - self.left) as usize) * 3;
        &mut self.pixels[byte(columns.start)..byte(columns.end)]
    }

    /// Put an image on top of what is already there. Only the tiles in view
    /// are opened, and each only down to the last visible row.
    pub fn draw(&mut self, folder: &Path, image: &MapImage, level: u8) -> Result<()> {
        let (columns, rows) = image.axes(level);
        for row in touched(rows, self.top, self.height) {
            for column in touched(columns, self.left, self.width) {
                let path = folder.join(tile_path(level, row, column));
                self.draw_tile(&path, (columns, column), (rows, row))?;
            }
        }
        Ok(())
    }

    fn draw_tile(
        &mut self,
        path: &Path,
        (columns, column): (Axis, u32),
        (rows, row): (Axis, u32),
    ) -> Result<()> {
        let visible_columns = overlap(columns.core(column), self.left, self.width);
        let visible_rows = overlap(rows.core(row), self.top, self.height);
        let first = columns.file(column).start;
        let byte = |column: u32| (column - first) as usize * 4;
        let mut reader = open_for_display(path)?;
        let mut pixels = Vec::new();
        for y in rows.file(row).start..visible_rows.end {
            next_display_row(&mut reader, &mut pixels)?;
            if y >= visible_rows.start {
                let source = &pixels[byte(visible_columns.start)..byte(visible_columns.end)];
                blend(self.row(&visible_columns, y), source);
            }
        }
        Ok(())
    }
}

/// Tiles whose core lies at least partly in the section.
fn touched(axis: Axis, start: u32, length: u32) -> Range<u32> {
    start / axis.tile..(start + length).div_ceil(axis.tile)
}

fn overlap(range: Range<u32>, start: u32, length: u32) -> Range<u32> {
    range.start.max(start)..range.end.min(start + length)
}

fn blend(target: &mut [u8], source: &[u8]) {
    let (target, _) = target.as_chunks_mut();
    let (source, _) = source.as_chunks();
    for ([red, green, blue], source) in target.iter_mut().zip(source) {
        let [new_red, new_green, new_blue, opacity] = *source;
        *red = mix(*red, new_red, opacity);
        *green = mix(*green, new_green, opacity);
        *blue = mix(*blue, new_blue, opacity);
    }
}

/// `new` over `old` with an opacity from 0 to 255.
pub(crate) fn mix(old: u8, new: u8, opacity: u8) -> u8 {
    let opacity = u32::from(opacity);
    let sum = u32::from(new) * opacity + u32::from(old) * (255 - opacity);
    u8::try_from((sum + 127) / 255).unwrap_or(u8::MAX)
}

/// Compare all tiles below a folder of maps with their checksums. Returns the
/// number of tiles.
pub fn check(maps: &Path) -> Result<usize> {
    let mut checked = 0;
    let Ok(folders) = fs::read_dir(maps) else {
        return Ok(0);
    };
    for folder in folders {
        let folder = folder?.path();
        let Ok(manifest) = fs::read(folder.join(MANIFEST)) else {
            continue;
        };
        let manifest: Manifest =
            serde_json::from_slice(&manifest).context("Damaged list of map tiles")?;
        for tile in manifest.tiles {
            let path = folder.join(&tile.path);
            if checksum(&path).ok().as_ref() != Some(&tile.sha256) {
                bail!("Missing or damaged map tile: {}", path.display());
            }
            checked += 1;
        }
    }
    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIT: (u32, u32) = (1024, 768);

    /// Pixels that differ everywhere, so that every shift is noticed.
    fn noise(length: usize) -> Vec<u8> {
        let mut state = 1u32;
        let next = |_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_be_bytes()[0]
        };
        (0..length).map(next).collect()
    }

    fn write_png(path: &Path, header: Info, pixels: &[u8]) {
        let encoder = Encoder::with_info(File::create(path).unwrap(), header).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
    }

    fn read_png(path: &Path) -> (Vec<u8>, Info<'static>) {
        let mut reader = open(path, Transformations::IDENTITY).unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        (pixels, reader.info().clone())
    }

    fn header(width: u32, height: u32, color: ColorType, depth: BitDepth) -> Info<'static> {
        let mut header = Info::with_size(width, height);
        header.color_type = color;
        header.bit_depth = depth;
        header
    }

    /// Put the cores together again and compare every byte, also those of the
    /// overlap.
    fn assert_exact(folder: &Path, header: &Info, pixels: &[u8]) {
        let bits = header.bits_per_pixel();
        let byte = |pixel: u32| (pixel as usize * bits).div_ceil(8);
        let line = byte(header.width);
        let mut rebuilt = vec![0; pixels.len()];
        let manifest = fs::read(folder.join(MANIFEST)).unwrap();
        let manifest: Manifest = serde_json::from_slice(&manifest).unwrap();
        for tile in manifest.tiles.iter().filter(|t| t.level == 0) {
            let (data, info) = read_png(&folder.join(&tile.path));
            assert_eq!((info.width, info.height), (tile.width, tile.height));
            assert_eq!(info.color_type, header.color_type);
            assert_eq!(info.bit_depth, header.bit_depth);
            assert_eq!(info.palette, header.palette);
            assert_eq!(info.trns, header.trns);
            assert_eq!(info.icc_profile, header.icc_profile);
            let [left, top, right, bottom] = tile.file;
            for (row, data) in (top..bottom).zip(data.chunks(byte(tile.width))) {
                let start = row as usize * line;
                assert_eq!(data, &pixels[start + byte(left)..start + byte(right)]);
                let [core_left, core_top, core_right, core_bottom] = tile.core;
                if (core_top..core_bottom).contains(&row) {
                    let from = byte(core_left) - byte(left);
                    let to = byte(core_right) - byte(left);
                    rebuilt[start + byte(core_left)..start + byte(core_right)]
                        .copy_from_slice(&data[from..to]);
                }
            }
        }
        assert!(rebuilt == pixels, "the rebuilt image differs");
    }

    #[test]
    fn tiles_overlap_as_documented() {
        let image = MapImage::new(20_000, 12_000, FIT);
        let (columns, rows) = image.axes(0);
        assert_eq!((columns.count(), rows.count()), (10, 6));
        assert_eq!((columns.core(0), columns.file(0)), (0..2048, 0..2080));
        assert_eq!((columns.core(1), columns.file(1)), (2048..4096, 2016..4128));
        assert_eq!(columns.file(9).end, 20_000);
        assert_eq!(image.levels, 6);
        assert_eq!(image.size(5), (625, 375));
        // The largest allowed side still fits with 64 pixels per pixel.
        assert_eq!(MapImage::new(100, MAX_SIDE, FIT).levels, 7);
    }

    #[test]
    fn every_kind_of_image_is_rebuilt_exactly() {
        let mut indexed = header(2085, 2049, ColorType::Indexed, BitDepth::Four);
        indexed.palette = Some(noise(16 * 3).into());
        indexed.trns = Some(noise(16).into());
        indexed.icc_profile = Some(noise(500).into());
        let mut bits = header(4097, 9, ColorType::Grayscale, BitDepth::One);
        bits.trns = Some(vec![0, 1].into());
        let cases = [
            header(2300, 2100, ColorType::Rgba, BitDepth::Eight),
            header(2049, 65, ColorType::Rgb, BitDepth::Sixteen),
            indexed,
            bits,
            header(1, 1, ColorType::GrayscaleAlpha, BitDepth::Eight),
        ];
        for header in cases {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("1");
            fs::create_dir(&folder).unwrap();
            let source = dir.path().join("map.png");
            let line = (header.width as usize * header.bits_per_pixel()).div_ceil(8);
            let mut pixels = noise(line * header.height as usize);
            // Unused bits at the end of a row have no meaning.
            let unused = line * 8 - header.width as usize * header.bits_per_pixel();
            for row in pixels.chunks_mut(line) {
                *row.last_mut().unwrap() &= u8::MAX << unused;
            }
            write_png(&source, header.clone(), &pixels);
            import(&source, &folder, FIT).unwrap();
            let (read, header) = read_png(&source);
            assert!(read == pixels);
            assert_exact(&folder, &header, &pixels);
            assert!(check(dir.path()).unwrap() > 0);

            fs::write(folder.join("0/0-0.png"), "damaged").unwrap();
            assert!(check(dir.path()).is_err());
        }
    }

    #[test]
    fn smaller_levels_average_visible_colors() {
        let red = [200, 0, 0, 255];
        let clear = [9, 9, 9, 0];
        let row = [red, clear, red].concat();
        // Two of four pixels are visible; the lone third column stays opaque.
        assert_eq!(halve(&row, &row), [200, 0, 0, 128, 200, 0, 0, 255]);
        assert_eq!(halve(&clear, &clear), [0, 0, 0, 0]);
    }

    #[test]
    fn sections_across_tiles_are_seamless() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("map.png");
        let header = header(2100, 2100, ColorType::Rgb, BitDepth::Eight);
        let pixels = noise(2100 * 2100 * 3);
        write_png(&source, header, &pixels);
        let folder = dir.path().join("1");
        fs::create_dir(&folder).unwrap();
        let image = import(&source, &folder, FIT).unwrap();

        let mut canvas = Canvas::new(2000, 2010, 90, 80, [0; 3]);
        canvas.draw(&folder, &image, 0).unwrap();
        for row in 2010..2090 {
            let start = (row as usize * 2100 + 2000) * 3;
            let expected = &pixels[start..start + 90 * 3];
            assert_eq!(canvas.row(&(2000..2090), row), expected, "row {row}");
        }
    }

    #[test]
    fn broken_and_unsuitable_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("map.png");
        let folder = |name: &str| {
            let folder = dir.path().join(name);
            fs::create_dir(&folder).unwrap();
            folder
        };
        let refused = |source: &Path, folder: &Path| {
            let error = import(source, folder, FIT).unwrap_err();
            error.downcast::<crate::guild::Refusal>().unwrap().en
        };
        fs::write(&source, "GIF89a").unwrap();
        assert!(refused(&source, &folder("a")).contains("readable"));

        let small = header(300, 300, ColorType::Rgb, BitDepth::Eight);
        write_png(&source, small.clone(), &noise(300 * 300 * 3));
        let complete = fs::read(&source).unwrap();
        fs::write(&source, &complete[..complete.len() / 2]).unwrap();
        assert!(refused(&source, &folder("b")).contains("readable"));

        let mut interlaced = small;
        interlaced.interlaced = true;
        write_png(&source, interlaced, &noise(300 * 300 * 3));
        assert!(refused(&source, &folder("c")).contains("interlacing"));

        let huge = header(MAX_SIDE + 1, 1, ColorType::Grayscale, BitDepth::One);
        write_png(&source, huge, &[0; 6145]);
        assert!(refused(&source, &folder("d")).contains("too large"));
    }
}
