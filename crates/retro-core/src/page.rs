//! Page geometry for the typewriter model.
//!
//! In Retro Writer one terminal cell is one character on paper. The pitch is
//! fixed at 10 characters per inch and 6 lines per inch, which is what
//! Courier at 12 pt gives. A length in inches therefore maps to a whole
//! number of cells: one inch is 10 columns wide and 6 rows tall.

/// Horizontal pitch: characters (columns) per inch.
pub const CPI: f32 = 10.0;

/// Vertical pitch: lines (rows) per inch.
pub const LPI: f32 = 6.0;

/// Page margins, in inches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

impl Margins {
    /// The same margin on all four sides.
    pub fn uniform(inches: f32) -> Self {
        Self {
            top: inches,
            bottom: inches,
            left: inches,
            right: inches,
        }
    }
}

/// A rectangle measured in page cells.
///
/// `(col, row)` is its top-left cell; `(0, 0)` is the top-left cell of the
/// sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRect {
    pub col: u16,
    pub row: u16,
    pub cols: u16,
    pub rows: u16,
}

impl CellRect {
    /// First column to the right of the rectangle.
    pub fn right(&self) -> u16 {
        self.col + self.cols
    }

    /// First row below the rectangle.
    pub fn bottom(&self) -> u16 {
        self.row + self.rows
    }

    /// Whether the cell at `(col, row)` lies inside the rectangle.
    pub fn contains(&self, col: u16, row: u16) -> bool {
        col >= self.col && col < self.right() && row >= self.row && row < self.bottom()
    }
}

/// Paper size and margins of a document, in inches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width_in: f32,
    pub height_in: f32,
    pub margins: Margins,
}

impl PageSetup {
    /// US Letter (8.5 x 11 in) with one-inch margins.
    pub fn letter() -> Self {
        Self {
            width_in: 8.5,
            height_in: 11.0,
            margins: Margins::uniform(1.0),
        }
    }

    /// Width of the sheet in cells. A partial last column does not count.
    pub fn cols(&self) -> u16 {
        (self.width_in * CPI).floor() as u16
    }

    /// Height of the sheet in cells. A partial last row does not count.
    pub fn rows(&self) -> u16 {
        (self.height_in * LPI).floor() as u16
    }

    /// The part of the sheet where text goes: the sheet minus its margins.
    ///
    /// Each margin is rounded to the nearest whole cell. If the margins are
    /// larger than the sheet, the text area is empty rather than negative.
    pub fn text_area(&self) -> CellRect {
        let left = (self.margins.left * CPI).round() as u16;
        let right = (self.margins.right * CPI).round() as u16;
        let top = (self.margins.top * LPI).round() as u16;
        let bottom = (self.margins.bottom * LPI).round() as u16;

        CellRect {
            col: left,
            row: top,
            cols: self.cols().saturating_sub(left + right),
            rows: self.rows().saturating_sub(top + bottom),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letter_is_85_by_66_cells() {
        let page = PageSetup::letter();
        assert_eq!(page.cols(), 85);
        assert_eq!(page.rows(), 66);
    }

    #[test]
    fn letter_text_area_is_65_by_54_cells() {
        let area = PageSetup::letter().text_area();
        assert_eq!(
            area,
            CellRect {
                col: 10,
                row: 6,
                cols: 65,
                rows: 54
            }
        );
    }

    #[test]
    fn margins_can_differ_on_each_side() {
        let mut page = PageSetup::letter();
        page.margins = Margins {
            top: 0.5,
            bottom: 1.0,
            left: 1.5,
            right: 0.5,
        };
        let area = page.text_area();
        assert_eq!(area.col, 15);
        assert_eq!(area.row, 3);
        assert_eq!(area.cols, 85 - 15 - 5);
        assert_eq!(area.rows, 66 - 3 - 6);
    }

    #[test]
    fn a4_drops_the_partial_column() {
        // A4 is 8.27 x 11.69 in: 82.7 columns and 70.1 rows.
        let page = PageSetup {
            width_in: 8.27,
            height_in: 11.69,
            margins: Margins::uniform(1.0),
        };
        assert_eq!(page.cols(), 82);
        assert_eq!(page.rows(), 70);
    }

    #[test]
    fn oversized_margins_give_an_empty_text_area() {
        let mut page = PageSetup::letter();
        page.margins = Margins::uniform(6.0);
        let area = page.text_area();
        assert_eq!(area.cols, 0);
        assert_eq!(area.rows, 0);
    }

    #[test]
    fn contains_excludes_the_right_and_bottom_edges() {
        let area = PageSetup::letter().text_area();
        assert!(area.contains(10, 6));
        assert!(area.contains(74, 59));
        assert!(!area.contains(75, 59));
        assert!(!area.contains(74, 60));
        assert!(!area.contains(9, 6));
    }
}
