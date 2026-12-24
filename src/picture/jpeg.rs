//! Reads JPEG pictures: baseline and progressive, 8 bits, gray or color.
//!
//! A file with a damaged header is an error. Damage in the picture data only
//! leaves parts gray or wrong.

pub use super::Picture;
use super::colors::{Plane, assemble};
use super::huffman::{Bits, Table};
use super::scan::{self, Band, ZIGZAG};
use super::{MOST_PIXELS, filled, idct};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// Real files have about ten scans. This many stops files that are made to take
/// forever.
const MOST_SCANS: u32 = 64;

struct Component {
    id: u8,
    /// How many blocks it has in one group of blocks.
    across: usize,
    down: usize,
    quant_index: usize,
    /// The table that was there when its first scan came.
    quant: Option<[u16; 64]>,
    /// The size in blocks, filled up to whole groups.
    columns: usize,
    rows: usize,
    plane: Plane,
    /// All numbers of all blocks, only for progressive files.
    numbers: Vec<[i16; 64]>,
    /// The first number of the block before.
    last: i32,
    dc: usize,
    ac: usize,
}

struct Frame {
    width: usize,
    height: usize,
    is_progressive: bool,
    /// The size in groups of blocks.
    groups_across: usize,
    groups_down: usize,
    components: Vec<Component>,
}

#[derive(Default)]
struct Decoder {
    quant: [Option<[u16; 64]>; 4],
    dc: [Option<Box<Table>>; 4],
    ac: [Option<Box<Table>>; 4],
    restart_interval: usize,
    /// What an Adobe marker says about the colors.
    adobe: Option<u8>,
    frame: Option<Frame>,
    scans: u32,
}

fn word(data: &[u8], place: usize) -> usize {
    usize::from(data[place]) << 8 | usize::from(data[place + 1])
}

pub fn decode(data: &[u8]) -> Result<Picture, &'static str> {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return Err("not a JPEG file");
    }
    let mut decoder = Decoder::default();
    let mut place = 2;
    loop {
        // Markers can have any number of 0xFF before them, and damaged files
        // other bytes too.
        while place < data.len() && data[place] != 0xFF {
            place += 1;
        }
        while place < data.len() && data[place] == 0xFF {
            place += 1;
        }
        let Some(&marker) = data.get(place) else {
            break;
        };
        place += 1;
        match marker {
            0xD9 => break,
            0x00 | 0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }
        let length = if place + 2 <= data.len() {
            word(data, place)
        } else {
            0
        };
        if length < 2 || place + length > data.len() {
            break;
        }
        let part = &data[place + 2..place + length];
        place += length;
        let result = match marker {
            0xC0..=0xC2 => decoder.start_frame(part, marker == 0xC2),
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => Err("this kind of JPEG is not known"),
            0xC4 => decoder.tables(part),
            0xDB => decoder.quant_tables(part),
            0xDD if part.len() >= 2 => {
                decoder.restart_interval = word(part, 0);
                Ok(())
            }
            0xEE if part.len() >= 12 && part.starts_with(b"Adobe") => {
                decoder.adobe = Some(part[11]);
                Ok(())
            }
            0xDA => match decoder.scan(part, data, place) {
                Ok(end) => {
                    place = end;
                    Ok(())
                }
                Err(error) => Err(error),
            },
            _ => Ok(()),
        };
        if let Err(error) = result {
            // After the first scan there is something to show.
            if decoder.scans == 0 {
                return Err(error);
            }
            break;
        }
    }
    decoder.finish()
}

impl Decoder {
    fn start_frame(&mut self, part: &[u8], is_progressive: bool) -> Result<(), &'static str> {
        if self.frame.is_some() || part.len() < 6 {
            return Err("damaged header");
        }
        if part[0] != 8 {
            return Err("only 8 bits for each color are known");
        }
        let (height, width) = (word(part, 1), word(part, 3));
        if width == 0 || height == 0 || width as u64 * height as u64 > MOST_PIXELS {
            return Err("the picture is empty or too large");
        }
        let count = usize::from(part[5]);
        if !(count == 1 || count == 3) || part.len() < 6 + 3 * count {
            return Err("only gray and three colors are known");
        }
        let (entries, _) = part[6..6 + 3 * count].as_chunks::<3>();
        let mut most = (1, 1);
        for entry in entries {
            let (across, down) = (usize::from(entry[1] >> 4), usize::from(entry[1] & 15));
            if !(1..=2).contains(&across) || !(1..=2).contains(&down) || entry[2] > 3 {
                return Err("unknown sampling");
            }
            most = (most.0.max(across), most.1.max(down));
        }
        // A gray picture has no groups.
        if count == 1 {
            most = (1, 1);
        }
        let groups_across = width.div_ceil(8 * most.0);
        let groups_down = height.div_ceil(8 * most.1);
        let mut components = Vec::new();
        for entry in entries {
            let (mut across, mut down) = (usize::from(entry[1] >> 4), usize::from(entry[1] & 15));
            if count == 1 {
                (across, down) = (1, 1);
            }
            let (columns, rows) = (groups_across * across, groups_down * down);
            let blocks = if is_progressive { columns * rows } else { 0 };
            components.push(Component {
                id: entry[0],
                across,
                down,
                quant_index: usize::from(entry[2]),
                quant: None,
                columns,
                rows,
                plane: Plane {
                    samples: filled(128, columns * rows * 64)?,
                    stride: columns * 8,
                    width: (width * across).div_ceil(most.0),
                    height: (height * down).div_ceil(most.1),
                    step_x: most.0 / across,
                    step_y: most.1 / down,
                },
                numbers: filled([0; 64], blocks)?,
                last: 0,
                dc: 0,
                ac: 0,
            });
        }
        self.frame = Some(Frame {
            width,
            height,
            is_progressive,
            groups_across,
            groups_down,
            components,
        });
        Ok(())
    }

    fn quant_tables(&mut self, mut part: &[u8]) -> Result<(), &'static str> {
        while let Some((&first, rest)) = part.split_first() {
            let (size, index) = (usize::from(first >> 4) + 1, usize::from(first & 15));
            if size > 2 || index > 3 || rest.len() < 64 * size {
                return Err("damaged quantization table");
            }
            let mut table = [0; 64];
            for (k, bytes) in rest[..64 * size].chunks_exact(size).enumerate() {
                table[usize::from(ZIGZAG[k])] = bytes
                    .iter()
                    .fold(0, |value, &byte| value << 8 | u16::from(byte));
            }
            self.quant[index] = Some(table);
            part = &rest[64 * size..];
        }
        Ok(())
    }

    fn tables(&mut self, mut part: &[u8]) -> Result<(), &'static str> {
        while part.len() >= 17 {
            let (class, index) = (part[0] >> 4, usize::from(part[0] & 15));
            let counts = &part[1..17];
            let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
            if class > 1 || index > 3 || part.len() < 17 + total {
                return Err("damaged Huffman table");
            }
            let table = Box::new(Table::new(counts, &part[17..17 + total])?);
            if class == 0 {
                self.dc[index] = Some(table);
            } else {
                self.ac[index] = Some(table);
            }
            part = &part[17 + total..];
        }
        Ok(())
    }

    /// Decodes one scan, whose data starts at `place`. Returns where to look
    /// for the next marker.
    fn scan(&mut self, part: &[u8], data: &[u8], place: usize) -> Result<usize, &'static str> {
        let frame = self.frame.as_mut().ok_or("damaged header")?;
        let count = usize::from(*part.first().ok_or("damaged scan")?);
        if count == 0 || count > frame.components.len() || part.len() < 4 + 2 * count {
            return Err("damaged scan");
        }
        if self.scans >= MOST_SCANS {
            return Err("too many scans");
        }
        let mut chosen = [0; 3];
        for i in 0..count {
            let (id, tables) = (part[1 + 2 * i], part[2 + 2 * i]);
            let at = frame.components.iter().position(|c| c.id == id);
            let at = at.ok_or("damaged scan")?;
            if chosen[..i].contains(&at) || tables >> 4 > 3 || tables & 15 > 3 {
                return Err("damaged scan");
            }
            chosen[i] = at;
            let component = &mut frame.components[at];
            component.dc = usize::from(tables >> 4);
            component.ac = usize::from(tables & 15);
            component.last = 0;
            if component.quant.is_none() {
                component.quant = self.quant[component.quant_index];
            }
            if component.quant.is_none() {
                return Err("missing quantization table");
            }
        }
        let chosen = &chosen[..count];
        let [start, end, bit] = [
            part[1 + 2 * count],
            part[2 + 2 * count],
            part[3 + 2 * count],
        ];
        let band = Band {
            start: usize::from(start),
            end: usize::from(end),
            is_refining: bit >> 4 != 0,
            low: u32::from(bit & 15),
        };
        let is_progressive = frame.is_progressive;
        if is_progressive {
            let is_first_number = band.start == 0 && band.end == 0;
            let is_others = band.start > 0 && band.start <= band.end && band.end < 64 && count == 1;
            if !(is_first_number || is_others) || band.low > 13 {
                return Err("damaged scan");
            }
        }
        for &at in chosen {
            let component = &frame.components[at];
            let needs_dc = !is_progressive || (band.start == 0 && !band.is_refining);
            let needs_ac = !is_progressive || band.start > 0;
            if (needs_dc && self.dc[component.dc].is_none())
                || (needs_ac && self.ac[component.ac].is_none())
            {
                return Err("missing Huffman table");
            }
        }
        self.scans += 1;

        // With one component, the groups are single blocks of its own size.
        let (across, down) = if count == 1 {
            let plane = &frame.components[chosen[0]].plane;
            (plane.width.div_ceil(8), plane.height.div_ceil(8))
        } else {
            (frame.groups_across, frame.groups_down)
        };
        let mut bits = Bits::new(data, place);
        let mut run = 0;
        for group in 0..across * down {
            if self.restart_interval > 0 && group > 0 && group % self.restart_interval == 0 {
                if !bits.restart() {
                    break;
                }
                run = 0;
                for &at in chosen {
                    frame.components[at].last = 0;
                }
            }
            if bits.is_spent() && self.restart_interval == 0 {
                break;
            }
            let mut is_broken = false;
            for &at in chosen {
                let component = &mut frame.components[at];
                let (wide, high) = if count == 1 {
                    (1, 1)
                } else {
                    (component.across, component.down)
                };
                for i in 0..wide * high {
                    let column = (group % across) * wide + i % wide;
                    let row = (group / across) * high + i / wide;
                    if column >= component.columns || row >= component.rows || bits.is_spent() {
                        continue;
                    }
                    let index = row * component.columns + column;
                    let result = if is_progressive {
                        let block = &mut component.numbers[index];
                        if band.start == 0 {
                            let dc = self.dc[component.dc].as_deref();
                            scan::first_number(&mut bits, block, dc, band, &mut component.last)
                        } else if let Some(ac) = &self.ac[component.ac] {
                            if band.is_refining {
                                scan::others_again(&mut bits, block, ac, band, &mut run)
                            } else {
                                scan::others_first(&mut bits, block, ac, band, &mut run)
                            }
                        } else {
                            None
                        }
                    } else if let (Some(dc), Some(ac), Some(quant)) = (
                        &self.dc[component.dc],
                        &self.ac[component.ac],
                        &component.quant,
                    ) {
                        let mut block = [0; 64];
                        let result =
                            scan::whole(&mut bits, &mut block, dc, ac, &mut component.last);
                        if result.is_some() {
                            let stride = component.plane.stride;
                            let start = row * 8 * stride + column * 8;
                            let samples = &mut component.plane.samples[start..];
                            idct::transform(&block, quant, samples, stride);
                        }
                        result
                    } else {
                        None
                    };
                    is_broken |= result.is_none();
                }
            }
            // After a wrong code only a restart marker leads back.
            if is_broken && self.restart_interval == 0 {
                break;
            }
        }
        Ok(bits.place)
    }

    fn finish(self) -> Result<Picture, &'static str> {
        let mut frame = self.frame.ok_or("there is no picture in the file")?;
        if self.scans == 0 {
            return Err("there is no picture in the file");
        }
        for component in &mut frame.components {
            let Some(quant) = &component.quant else {
                continue;
            };
            let stride = component.plane.stride;
            for (index, block) in component.numbers.iter().enumerate() {
                let (column, row) = (index % component.columns, index / component.columns);
                let start = row * 8 * stride + column * 8;
                idct::transform(block, quant, &mut component.plane.samples[start..], stride);
            }
            component.numbers = Vec::new();
        }
        let named_rgb =
            frame.components.len() == 3 && frame.components.iter().map(|c| c.id).eq(*b"RGB");
        let is_rgb = self.adobe.map_or(named_rgb, |transform| transform == 0);
        let planes: Vec<Plane> = frame.components.into_iter().map(|c| c.plane).collect();
        assemble(&planes, frame.width, frame.height, is_rgb)
    }
}
