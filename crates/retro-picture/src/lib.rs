//! Pictures as colors: reading the file of a picture and making it small
//! enough to be drawn with characters.
//!
//! A terminal draws characters, not pixels. But one character, the lower
//! half block `▄`, splits its cell in two: the top half shows the
//! background color and the bottom half the color of the character. With
//! it a cell is two pixels, one over the other, and since a cell is about
//! twice as tall as it is wide, those pixels are close to square. That is
//! how `catimg` shows pictures, and how they are shown here.
//!
//! So a picture that takes 60 cells across and 20 rows on paper is drawn
//! as 60 by 40 colors. It is a preview: the document keeps the whole file
//! (see `retro_core::picture`), and what is saved or printed has all of
//! its pixels.
//!
//! Some terminals can do better and draw real pixels in their cells. For
//! them the same picture is made the size of its cells in pixels of the
//! screen: 60 cells of 10 pixels are 600 pixels across (see `Raster`).
//!
//! The cells of a terminal are not the shape of the cells of the paper.
//! On paper a cell is 1/10 of an inch by 1/6: six tenths as wide as it is
//! tall. On screen it is about half as wide as it is tall. A picture that
//! has its true shape on paper would look stretched tall if it filled the
//! same cells on screen. Instead it is drawn in its true shape inside the
//! cells it takes, and the part of them it does not fill, a band above
//! and below, is left in a color of its own, the mat: like a photograph
//! in a mount, the picture and the room it takes can both be seen.
//!
//! One kind of picture is not kept as it came. A camera held sideways
//! does not turn the pixels: it writes them as its sensor saw them and
//! adds a note, "turn this to show it". Programs that draw a picture from
//! its pixels alone, as LibreOffice and PDF viewers do with the ones in a
//! document, would show it lying on its side. So a picture with such a
//! note is turned when it is put in, once, and written again upright (see
//! `load`).

use std::io::Cursor;
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use retro_core::picture::{PictureData, PictureKind};

/// A color: how much red, green and blue it has.
pub type Rgb = [u8; 3];

/// The largest file taken as a picture, in bytes. A document carries its
/// pictures whole, and one this size is already a heavy document.
pub const LARGEST_FILE: u64 = 50 * 1024 * 1024;

/// How good the JPEG file of a picture that had to be turned is, out of
/// 100: high enough that the turning cannot be told from the original.
const TURNED_QUALITY: u8 = 95;

/// A picture read from a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub picture: PictureData,
    /// Whether it had a note to be shown turned, and was turned.
    pub was_turned: bool,
}

/// Reads a file as a picture for a document: its bytes, if they are a PNG
/// or a JPEG file. Whether the pixels inside are sound is found out when
/// they are first drawn (see `Preview::new`).
///
/// A picture with a note to be shown turned or mirrored is opened, turned
/// and written again: a JPEG as a JPEG of high quality, a PNG as a PNG.
/// Any other is kept byte for byte.
pub fn load(path: &Path) -> Result<Loaded, String> {
    let picture = read(path)?;
    match upright(&picture)? {
        Some(turned) => Ok(Loaded {
            picture: turned,
            was_turned: true,
        }),
        None => Ok(Loaded {
            picture,
            was_turned: false,
        }),
    }
}

/// The same picture with its pixels the right way up, if it has a note
/// that says they are not. `None` for one that needs no turning.
fn upright(data: &PictureData) -> Result<Option<PictureData>, String> {
    let kind = data.kind();
    let problem =
        |error: image::ImageError| format!("The {} picture cannot be read: {error}", kind.name());
    let mut decoder = reader(data)?.into_decoder().map_err(problem)?;
    let orientation = decoder.orientation().map_err(problem)?;
    if orientation == Orientation::NoTransforms {
        return Ok(None);
    }
    let mut picture = DynamicImage::from_decoder(decoder).map_err(problem)?;
    picture.apply_orientation(orientation);

    let mut bytes = Cursor::new(Vec::new());
    let written = match kind {
        PictureKind::Png => picture.write_to(&mut bytes, ImageFormat::Png),
        PictureKind::Jpeg => {
            // JPEG has grays and colors, and nothing to see through.
            let picture = if picture.color().has_color() {
                DynamicImage::ImageRgb8(picture.to_rgb8())
            } else {
                DynamicImage::ImageLuma8(picture.to_luma8())
            };
            picture.write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, TURNED_QUALITY))
        }
        // A formula never gets this far: it has no pixels to read.
        PictureKind::Formula => return Ok(None),
    };
    written.map_err(|error| format!("The picture could not be turned: {error}"))?;
    PictureData::from_bytes(bytes.into_inner())
        .map(Some)
        .ok_or_else(|| "The picture could not be turned".to_string())
}

/// The bytes of a file, if they are a picture a document takes.
fn read(path: &Path) -> Result<PictureData, String> {
    let name = path.display();
    let size = std::fs::metadata(path)
        .map_err(|error| format!("Cannot read {name}: {error}"))?
        .len();
    if size > LARGEST_FILE {
        let most = LARGEST_FILE / (1024 * 1024);
        return Err(format!(
            "{name} is too large: pictures can be up to {most} MB"
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| format!("Cannot read {name}: {error}"))?;
    PictureData::from_bytes(bytes).ok_or_else(|| format!("{name} is not a PNG or JPEG picture"))
}

/// What reads the pixels of a picture out of its bytes. A formula has
/// none: it is drawn with characters, by `retro-math`.
fn reader(data: &PictureData) -> Result<ImageReader<Cursor<&[u8]>>, String> {
    let format = match data.kind() {
        PictureKind::Png => ImageFormat::Png,
        PictureKind::Jpeg => ImageFormat::Jpeg,
        PictureKind::Formula => return Err("A formula has no pixels".to_string()),
    };
    // The reader refuses pictures that would need more memory than is
    // reasonable, rather than trying and failing.
    Ok(ImageReader::with_format(Cursor::new(data.bytes()), format))
}

/// All the pixels of a picture.
fn decode(data: &PictureData) -> Result<DynamicImage, String> {
    reader(data)?
        .decode()
        .map_err(|error| format!("The {} picture cannot be read: {error}", data.kind().name()))
}

/// All the pixels of a picture, one after another from the top left, for
/// a file that wants them that way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Whether the picture has only grays: then `colors` holds one byte
    /// for each pixel. Otherwise three: red, green and blue.
    pub is_gray: bool,
    pub colors: Vec<u8>,
    /// How solid each pixel is, one byte each, from 0 for one that cannot
    /// be seen to 255. `None` for a picture that is solid all over.
    pub alpha: Option<Vec<u8>>,
}

impl Pixels {
    /// Reads every pixel of a picture. Fails if the file turns out to be
    /// damaged.
    pub fn new(data: &PictureData) -> Result<Self, String> {
        let picture = decode(data)?;
        let (width, height) = (picture.width(), picture.height());
        let is_gray = !picture.color().has_color();
        // Deeper pixels, of sixteen bits, are brought down to eight.
        let (colors, alpha): (Vec<u8>, Vec<u8>) = if is_gray {
            let pixels = picture.to_luma_alpha8();
            pixels
                .pixels()
                .map(|pixel| (pixel.0[0], pixel.0[1]))
                .unzip()
        } else {
            let pixels = picture.to_rgba8();
            let colors = pixels
                .pixels()
                .flat_map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]]);
            (
                colors.collect(),
                pixels.pixels().map(|pixel| pixel.0[3]).collect(),
            )
        };
        let is_solid = alpha.iter().all(|&solid| solid == u8::MAX);
        Ok(Self {
            width,
            height,
            is_gray,
            colors,
            alpha: (!is_solid).then_some(alpha),
        })
    }
}

/// A picture made small enough to draw with characters: for every cell it
/// takes, the color of its top half and the color of its bottom half.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    cols: u16,
    rows: u16,
    /// Two rows of colors to every row of cells, left to right and top to
    /// bottom.
    colors: Vec<Rgb>,
}

impl Preview {
    /// Reads a picture and draws it in a room `cols` cells across and
    /// `rows` rows down: as large as fits there in its true shape, taking
    /// the two halves of a cell for square pixels, and in the middle of
    /// the room. Where the picture can be seen through, `paper` shows;
    /// the part of the room it does not fill has the color `mat`.
    ///
    /// Fails if the file turns out to be damaged.
    pub fn new(
        data: &PictureData,
        cols: u16,
        rows: u16,
        paper: Rgb,
        mat: Rgb,
    ) -> Result<Self, String> {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let room = (u32::from(cols), 2 * u32::from(rows));
        let colors = in_room(data, room, paper, mat, Scaling::Averaged)?;
        Ok(Self { cols, rows, colors })
    }

    /// How many cells across the preview is.
    pub fn cols(&self) -> u16 {
        self.cols
    }

    /// How many rows of cells the preview has.
    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// The colors of the top half and of the bottom half of a cell.
    /// `None` outside the preview.
    pub fn cell(&self, col: u16, row: u16) -> Option<(Rgb, Rgb)> {
        if col >= self.cols || row >= self.rows {
            return None;
        }
        let across = usize::from(self.cols);
        let top = 2 * usize::from(row) * across + usize::from(col);
        Some((*self.colors.get(top)?, *self.colors.get(top + across)?))
    }
}

/// A picture drawn for a room measured in pixels of the screen, for a
/// terminal that can show pixels: three bytes to a pixel (red, green and
/// blue), left to right and top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raster {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

impl Raster {
    /// Reads a picture and draws it in a room of `width` by `height`
    /// pixels, the same way a `Preview` is drawn in its cells: as large
    /// as fits in its true shape, in the middle, over `paper` where it
    /// can be seen through, with `mat` around it.
    ///
    /// Fails if the file turns out to be damaged.
    pub fn new(
        data: &PictureData,
        width: u32,
        height: u32,
        paper: Rgb,
        mat: Rgb,
    ) -> Result<Self, String> {
        let (width, height) = (width.max(1), height.max(1));
        let colors = in_room(data, (width, height), paper, mat, Scaling::Smooth)?;
        Ok(Self {
            width,
            height,
            bytes: colors.into_flattened(),
        })
    }

    /// How many pixels across it is.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// How many rows of pixels it has.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Its pixels, three bytes each.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The same picture with every color halfway to another: how one
    /// that is selected is told apart.
    pub fn tinted(&self, toward: Rgb) -> Self {
        // In range: the average of two bytes.
        let halfway = |from: u8, to: u8| ((u16::from(from) + u16::from(to)) / 2) as u8;
        let bytes = self
            .bytes
            .iter()
            .zip(toward.iter().cycle())
            .map(|(&from, &to)| halfway(from, to))
            .collect();
        Self { bytes, ..*self }
    }
}

/// How a picture is brought to the size it is shown at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scaling {
    /// Every color is the plain average of the pixels it stands for:
    /// right for the few large "pixels" of a preview.
    Averaged,
    /// Colors are worked out from their neighbors along a curve, which
    /// keeps edges sharp and slopes even: right for real pixels.
    Smooth,
}

/// The colors of a room of `room.0` by `room.1` pixels with a picture in
/// it: as large as fits in its true shape and in the middle; `paper`
/// where the picture can be seen through and `mat` around it. Row after
/// row from the top, each from the left.
fn in_room(
    data: &PictureData,
    room: (u32, u32),
    paper: Rgb,
    mat: Rgb,
    scaling: Scaling,
) -> Result<Vec<Rgb>, String> {
    let picture = decode(data)?;
    let (width, height) = fitted(picture.width(), picture.height(), room);
    let sized = if (picture.width(), picture.height()) == (width, height) {
        picture
    } else if scaling == Scaling::Smooth {
        // The curve takes long over a picture many times too large, so
        // such a one is first averaged down to twice the size wanted.
        let (twice_across, twice_down) = (width.saturating_mul(2), height.saturating_mul(2));
        let near = if picture.width() > twice_across && picture.height() > twice_down {
            picture.thumbnail_exact(twice_across, twice_down)
        } else {
            picture
        };
        near.resize_exact(width, height, FilterType::CatmullRom)
    } else if picture.width() >= width && picture.height() >= height {
        // Made smaller, every color is the average of the pixels it
        // stands for.
        picture.thumbnail_exact(width, height)
    } else {
        picture.resize_exact(width, height, FilterType::Triangle)
    };
    let sized = sized.to_rgba8();

    let (left, top) = ((room.0 - width) / 2, (room.1 - height) / 2);
    let mut colors = Vec::with_capacity(room.0 as usize * room.1 as usize);
    for y in 0..room.1 {
        for x in 0..room.0 {
            let inside = x.checked_sub(left).zip(y.checked_sub(top));
            let pixel = inside
                .filter(|&(x, y)| x < width && y < height)
                .map(|(x, y)| sized.get_pixel(x, y).0);
            colors.push(match pixel {
                Some([red, green, blue, alpha]) => [
                    over(red, paper[0], alpha),
                    over(green, paper[1], alpha),
                    over(blue, paper[2], alpha),
                ],
                None => mat,
            });
        }
    }
    Ok(colors)
}

/// The largest size with the shape of a picture of `width` by `height`
/// pixels that fits in a room of `room.0` by `room.1`: one of the two is
/// all of the room, and neither is less than one.
fn fitted(width: u32, height: u32, room: (u32, u32)) -> (u32, u32) {
    let (width, height) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (across, down) = (u64::from(room.0.max(1)), u64::from(room.1.max(1)));
    // `a` times `b` over `c`, rounded to the nearest and never zero.
    let scaled = |a: u64, b: u64, c: u64| ((a * b + c / 2) / c).max(1);
    let (fit_across, fit_down) = if scaled(across, height, width) <= down {
        (across, scaled(across, height, width))
    } else {
        (scaled(down, width, height).min(across), down)
    };
    // In range: neither is more than the room, which came from a `u32`.
    (fit_across as u32, fit_down as u32)
}

/// One part of a color, of a pixel that lets `alpha` parts in 255 of what
/// is under it be covered, laid over the same part of the color under it.
fn over(color: u8, under: u8, alpha: u8) -> u8 {
    let (color, under, alpha) = (u32::from(color), u32::from(under), u32::from(alpha));
    // Rounded to the nearest. In range: an average of two bytes.
    ((color * alpha + under * (255 - alpha) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    const PAPER: Rgb = [250, 247, 240];
    const MAT: Rgb = [1, 2, 3];
    const RED: [u8; 4] = [200, 30, 30, 255];
    const BLUE: [u8; 4] = [20, 40, 220, 255];
    const GREEN: [u8; 4] = [10, 160, 60, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];

    /// The bytes of a file with a picture whose pixels `color` gives.
    fn file(
        width: u32,
        height: u32,
        format: ImageFormat,
        color: impl Fn(u32, u32) -> [u8; 4],
    ) -> Vec<u8> {
        let picture = RgbaImage::from_fn(width, height, |x, y| Rgba(color(x, y)));
        let mut bytes = Cursor::new(Vec::new());
        let picture = DynamicImage::ImageRgba8(picture);
        // JPEG has no way to say that a pixel can be seen through.
        let picture = match format {
            ImageFormat::Jpeg => DynamicImage::ImageRgb8(picture.to_rgb8()),
            _ => picture,
        };
        picture.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    fn png(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> PictureData {
        PictureData::from_bytes(file(width, height, ImageFormat::Png, color)).unwrap()
    }

    fn rgb(color: [u8; 4]) -> Rgb {
        [color[0], color[1], color[2]]
    }

    fn preview(data: &PictureData, cols: u16, rows: u16) -> Preview {
        Preview::new(data, cols, rows, PAPER, MAT).unwrap()
    }

    #[test]
    fn a_cell_is_two_pixels_one_over_the_other() {
        // Two cells across and one row: a picture of 2 by 2 pixels as is.
        let corners = |x, y| match (x, y) {
            (0, 0) => RED,
            (1, 0) => BLUE,
            (0, 1) => GREEN,
            _ => WHITE,
        };
        let preview = preview(&png(2, 2, corners), 2, 1);
        assert_eq!((preview.cols(), preview.rows()), (2, 1));
        assert_eq!(preview.cell(0, 0), Some((rgb(RED), rgb(GREEN))));
        assert_eq!(preview.cell(1, 0), Some((rgb(BLUE), rgb(WHITE))));
        // Outside it there is nothing.
        assert_eq!(preview.cell(2, 0), None);
        assert_eq!(preview.cell(0, 1), None);
    }

    #[test]
    fn a_large_picture_is_made_small_by_averaging_its_pixels() {
        // Left half red, right half blue; the shape of 4 cells by 3 rows.
        let halves = |x, _| if x < 60 { RED } else { BLUE };
        let preview = preview(&png(120, 180, halves), 4, 3);
        for row in 0..3 {
            assert_eq!(preview.cell(0, row), Some((rgb(RED), rgb(RED))));
            assert_eq!(preview.cell(1, row), Some((rgb(RED), rgb(RED))));
            assert_eq!(preview.cell(2, row), Some((rgb(BLUE), rgb(BLUE))));
            assert_eq!(preview.cell(3, row), Some((rgb(BLUE), rgb(BLUE))));
        }
        // A board of black and white squares of one pixel comes out gray.
        let board = |x: u32, y: u32| {
            if (x + y).is_multiple_of(2) {
                WHITE
            } else {
                [0, 0, 0, 255]
            }
        };
        let preview = Preview::new(&png(64, 64, board), 2, 1, PAPER, MAT).unwrap();
        let (top, _) = preview.cell(0, 0).unwrap();
        assert!(top.iter().all(|part| (120..=135).contains(part)), "{top:?}");
    }

    #[test]
    fn a_small_picture_is_made_large() {
        let halves = |_, y| if y == 0 { RED } else { BLUE };
        let preview = preview(&png(2, 2, halves), 6, 3);
        assert_eq!((preview.cols(), preview.rows()), (6, 3));
        assert_eq!(preview.cell(3, 0), Some((rgb(RED), rgb(RED))));
        assert_eq!(preview.cell(3, 2), Some((rgb(BLUE), rgb(BLUE))));
        // No room at all is taken as one cell.
        let preview = Preview::new(&png(1, 2, halves), 0, 0, PAPER, MAT).unwrap();
        assert_eq!(preview.cell(0, 0), Some((rgb(RED), rgb(BLUE))));
    }

    #[test]
    fn a_picture_keeps_its_shape_and_the_mat_fills_the_rest_of_its_room() {
        // The largest size of the same shape that fits in the room.
        assert_eq!(fitted(960, 600, (50, 38)), (50, 31));
        assert_eq!(fitted(600, 960, (50, 38)), (24, 38));
        assert_eq!(fitted(100, 100, (10, 10)), (10, 10));
        assert_eq!(fitted(1000, 1, (10, 10)), (10, 1));
        assert_eq!(fitted(1, 1000, (10, 10)), (1, 10));
        assert_eq!(fitted(0, 0, (0, 0)), (1, 1));

        // Twice as wide as tall, in a square room of 4 cells by 2 rows:
        // one row of pixels of mat above it and one below.
        let wide = preview(&png(40, 20, |_, _| RED), 4, 2);
        for col in 0..4 {
            assert_eq!(wide.cell(col, 0), Some((MAT, rgb(RED))));
            assert_eq!(wide.cell(col, 1), Some((rgb(RED), MAT)));
        }
        // Twice as tall as wide, in the same room: mat on both sides.
        let tall = preview(&png(20, 40, |_, _| BLUE), 4, 2);
        for row in 0..2 {
            assert_eq!(tall.cell(0, row), Some((MAT, MAT)));
            assert_eq!(tall.cell(1, row), Some((rgb(BLUE), rgb(BLUE))));
            assert_eq!(tall.cell(2, row), Some((rgb(BLUE), rgb(BLUE))));
            assert_eq!(tall.cell(3, row), Some((MAT, MAT)));
        }
        // What is left over and cannot be shared goes below.
        let odd = preview(&png(40, 10, |_, _| RED), 4, 2);
        assert_eq!(odd.cell(0, 0), Some((MAT, rgb(RED))));
        assert_eq!(odd.cell(0, 1), Some((MAT, MAT)));
    }

    #[test]
    fn the_paper_shows_where_the_picture_can_be_seen_through() {
        let clear = |x, _| match x {
            0 => [0, 0, 0, 0],
            1 => [0, 0, 0, 255],
            _ => [0, 0, 0, 128],
        };
        let preview = preview(&png(3, 2, clear), 3, 1);
        assert_eq!(preview.cell(0, 0), Some((PAPER, PAPER)));
        assert_eq!(preview.cell(1, 0), Some(([0, 0, 0], [0, 0, 0])));
        // Half black over the paper: half as light as the paper.
        assert_eq!(preview.cell(2, 0).unwrap().0, [125, 123, 120]);
        assert_eq!(over(255, 0, 255), 255);
        assert_eq!(over(255, 0, 0), 0);
        assert_eq!(over(10, 10, 77), 10);
    }

    #[test]
    fn a_picture_is_drawn_in_real_pixels_for_the_terminals_that_show_them() {
        // The same shape as its room of 6 by 4 pixels: it fills it.
        let halves = |x, _| if x < 30 { RED } else { BLUE };
        let raster = Raster::new(&png(60, 40, halves), 6, 4, PAPER, MAT).unwrap();
        assert_eq!((raster.width(), raster.height()), (6, 4));
        assert_eq!(raster.bytes().len(), 6 * 4 * 3);
        let pixel = |raster: &Raster, x: usize, y: usize| -> Rgb {
            let at = (y * raster.width() as usize + x) * 3;
            raster.bytes()[at..at + 3].try_into().unwrap()
        };
        // Its edge stays an edge: red on one side and blue on the other.
        // (Near the edge the curve goes a hair past the color, which is
        // what keeps the edge crisp.)
        let near = |color: Rgb, wanted: [u8; 4]| {
            let close = color
                .iter()
                .zip(wanted)
                .all(|(part, wanted)| part.abs_diff(wanted) <= 6);
            assert!(close, "{color:?} is not {wanted:?}");
        };
        assert_eq!(pixel(&raster, 0, 0), rgb(RED));
        near(pixel(&raster, 1, 3), RED);
        near(pixel(&raster, 4, 0), BLUE);
        assert_eq!(pixel(&raster, 5, 3), rgb(BLUE));

        // Twice as wide as tall in a square room: mat above and below,
        // and what cannot be shared goes below, as in a preview.
        let wide = Raster::new(&png(40, 20, |_, _| RED), 4, 5, PAPER, MAT).unwrap();
        assert_eq!(pixel(&wide, 0, 0), MAT);
        assert_eq!(pixel(&wide, 0, 1), rgb(RED));
        assert_eq!(pixel(&wide, 3, 2), rgb(RED));
        assert_eq!(pixel(&wide, 3, 3), MAT);
        assert_eq!(pixel(&wide, 3, 4), MAT);

        // The paper shows through, and a small picture is made large.
        let clear = Raster::new(&png(1, 1, |_, _| [0, 0, 0, 0]), 3, 3, PAPER, MAT).unwrap();
        assert!(clear.bytes().chunks(3).all(|color| color == PAPER));
        // No room at all is taken as one pixel.
        let least = Raster::new(&png(2, 2, |_, _| RED), 0, 0, PAPER, MAT).unwrap();
        assert_eq!((least.width(), least.height()), (1, 1));
        assert_eq!(least.bytes(), rgb(RED));

        // A picture many times too large comes out with the right colors.
        let sides = |x, _| if x < 450 { RED } else { BLUE };
        let large = Raster::new(&png(900, 600, sides), 9, 6, PAPER, MAT).unwrap();
        assert_eq!(pixel(&large, 0, 0), rgb(RED));
        assert_eq!(pixel(&large, 8, 5), rgb(BLUE));

        // A damaged file is an error.
        let whole = file(40, 40, ImageFormat::Png, |x, y| [x as u8, y as u8, 9, 255]);
        let cut = PictureData::from_bytes(whole[..whole.len() / 2].to_vec()).unwrap();
        assert!(Raster::new(&cut, 10, 10, PAPER, MAT).is_err());
    }

    #[test]
    fn a_selected_picture_is_tinted_halfway_to_another_color() {
        let raster = Raster::new(&png(2, 1, |_, _| [200, 100, 0, 255]), 2, 1, PAPER, MAT).unwrap();
        let tinted = raster.tinted([100, 200, 50]);
        assert_eq!((tinted.width(), tinted.height()), (2, 1));
        assert_eq!(tinted.bytes(), [150, 150, 25, 150, 150, 25]);
        assert_eq!(raster.bytes(), [200, 100, 0, 200, 100, 0]);
    }

    #[test]
    fn jpeg_pictures_are_read_too() {
        let bytes = file(64, 48, ImageFormat::Jpeg, |_, _| GREEN);
        let data = PictureData::from_bytes(bytes).unwrap();
        assert_eq!(data.kind(), PictureKind::Jpeg);
        assert_eq!((data.width(), data.height()), (64, 48));
        let preview = preview(&data, 8, 3);
        let (top, bottom) = preview.cell(4, 1).unwrap();
        // JPEG does not keep colors exactly.
        for (part, wanted) in top.iter().chain(&bottom).zip(rgb(GREEN).iter().cycle()) {
            assert!(part.abs_diff(*wanted) <= 4, "{top:?} {bottom:?}");
        }
    }

    #[test]
    fn a_damaged_file_is_an_error_and_not_a_crash() {
        let whole = file(40, 40, ImageFormat::Png, |x, y| [x as u8, y as u8, 9, 255]);
        // The start is fine, so it is taken for a picture...
        let cut = PictureData::from_bytes(whole[..60].to_vec()).unwrap();
        assert_eq!((cut.width(), cut.height()), (40, 40));
        // ...until its pixels are asked for.
        let error = Preview::new(&cut, 4, 2, PAPER, MAT).unwrap_err();
        assert!(
            error.starts_with("The PNG picture cannot be read: "),
            "{error}"
        );
        let whole = file(40, 40, ImageFormat::Jpeg, |_, _| RED);
        let cut = PictureData::from_bytes(whole[..whole.len() / 3].to_vec()).unwrap();
        assert!(Preview::new(&cut, 4, 2, PAPER, MAT).is_err());
    }

    #[test]
    fn all_the_pixels_of_a_picture_can_be_had_for_a_file() {
        // Two pixels: one red and solid, one blue that lets half through.
        let half = |x, _| if x == 0 { RED } else { [20, 40, 220, 128] };
        let pixels = Pixels::new(&png(2, 1, half)).unwrap();
        assert_eq!((pixels.width, pixels.height, pixels.is_gray), (2, 1, false));
        assert_eq!(pixels.colors, [200, 30, 30, 20, 40, 220]);
        assert_eq!(pixels.alpha, Some(vec![255, 128]));
        // Solid all over: no need to say so pixel by pixel.
        let pixels = Pixels::new(&png(2, 2, |_, _| GREEN)).unwrap();
        assert_eq!(pixels.alpha, None);
        assert_eq!(pixels.colors.len(), 2 * 2 * 3);
        // A picture of grays takes one byte to a pixel.
        let grays = image::GrayImage::from_fn(3, 1, |x, _| image::Luma([x as u8 * 100]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageLuma8(grays)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let data = PictureData::from_bytes(bytes.into_inner()).unwrap();
        let pixels = Pixels::new(&data).unwrap();
        assert!(pixels.is_gray);
        assert_eq!((pixels.colors, pixels.alpha), (vec![0, 100, 200], None));
        // A damaged file is an error here too.
        let whole = file(40, 40, ImageFormat::Png, |_, _| RED);
        let cut = PictureData::from_bytes(whole[..60].to_vec()).unwrap();
        assert!(Pixels::new(&cut).is_err());
    }

    #[test]
    fn a_file_is_loaded_only_if_it_is_a_picture() {
        let folder = std::env::temp_dir().join(format!("retro-picture-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let picture = folder.join("foto.png");
        let bytes = file(30, 20, ImageFormat::Png, |_, _| RED);
        std::fs::write(&picture, &bytes).unwrap();
        let loaded = load(&picture).unwrap();
        assert!(!loaded.was_turned);
        assert_eq!(loaded.picture.bytes(), bytes);
        assert_eq!((loaded.picture.width(), loaded.picture.height()), (30, 20));

        let text = folder.join("notas.txt");
        std::fs::write(&text, "hola").unwrap();
        assert_eq!(
            load(&text),
            Err(format!("{} is not a PNG or JPEG picture", text.display()))
        );
        let missing = folder.join("nada.png");
        let error = load(&missing).unwrap_err();
        assert!(
            error.starts_with(&format!("Cannot read {}: ", missing.display())),
            "{error}"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The same JPEG file with a note from the camera saying how to turn
    /// it to show it: an "Exif" segment right after the start of the
    /// file, with the one entry that says so.
    fn with_note(jpeg: &[u8], orientation: u8) -> Vec<u8> {
        let mut note = b"Exif\0\0".to_vec();
        // A tiny TIFF file: most significant byte first, one list of
        // entries at byte 8, one entry in it.
        note.extend(b"MM\0\x2A\0\0\0\x08\0\x01");
        // Entry 0x0112, "orientation": one short number.
        note.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
        note.extend([0, 0, 0, 0]);
        let length = u16::try_from(note.len() + 2).unwrap();
        let mut bytes = jpeg[..2].to_vec();
        bytes.extend([0xFF, 0xE1]);
        bytes.extend(length.to_be_bytes());
        bytes.extend(note);
        bytes.extend(&jpeg[2..]);
        bytes
    }

    #[test]
    fn a_photograph_taken_sideways_is_turned_upright_when_it_is_put_in() {
        let folder = std::env::temp_dir().join(format!("retro-turned-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // As the sensor saw it: wider than tall, red on the left and blue
        // on the right. The note says "turn a quarter to the right".
        let lying = file(
            80,
            40,
            ImageFormat::Jpeg,
            |x, _| if x < 40 { RED } else { BLUE },
        );
        let path = folder.join("foto.jpg");
        std::fs::write(&path, with_note(&lying, 6)).unwrap();
        let loaded = load(&path).unwrap();
        assert!(loaded.was_turned);
        // Now it is taller than wide, with the red on top, and it is a
        // JPEG file still, with no note left to turn it again.
        let picture = &loaded.picture;
        assert_eq!(picture.kind(), PictureKind::Jpeg);
        assert_eq!((picture.width(), picture.height()), (40, 80));
        assert_eq!(upright(picture), Ok(None));
        let preview = preview(picture, 4, 4);
        let near = |color: Rgb, wanted: [u8; 4]| {
            color
                .iter()
                .zip(wanted)
                .all(|(part, wanted)| part.abs_diff(wanted) <= 8)
        };
        let (top, _) = preview.cell(2, 0).unwrap();
        let (_, bottom) = preview.cell(2, 3).unwrap();
        assert!(near(top, RED) && near(bottom, BLUE), "{top:?} {bottom:?}");

        // With a note that says it is fine as it is, and with none, the
        // file is kept byte for byte.
        for bytes in [with_note(&lying, 1), lying.clone()] {
            std::fs::write(&path, &bytes).unwrap();
            let loaded = load(&path).unwrap();
            assert!(!loaded.was_turned);
            assert_eq!(loaded.picture.bytes(), bytes);
        }
        // Upside down: the same size, and the blue comes first.
        std::fs::write(&path, with_note(&lying, 3)).unwrap();
        let loaded = load(&path).unwrap();
        assert!(loaded.was_turned);
        assert_eq!((loaded.picture.width(), loaded.picture.height()), (80, 40));
        let (left, _) = Preview::new(&loaded.picture, 4, 1, PAPER, MAT)
            .unwrap()
            .cell(0, 0)
            .unwrap();
        assert!(near(left, BLUE), "{left:?}");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
