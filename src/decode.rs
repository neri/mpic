use crate::{chunk::UNCOMPRESSED_SIZE, color::*, *};
use core::marker::PhantomData;
use heapless::Vec;

#[cfg(feature = "embedded")]
use embedded_graphics::{prelude::*, primitives::Rectangle};

type Planes = ([u8; 64], [u8; 64], [u8; 64]);

type Samples = Vec<u8, UNCOMPRESSED_SIZE>;

#[cfg(feature = "alloc")]
fn allocate_output(len: usize) -> Result<alloc::vec::Vec<u8>, DecodeError> {
    let mut output = alloc::vec::Vec::new();
    output
        .try_reserve_exact(len)
        .map_err(|_| DecodeError::AllocationFailed)?;
    output.resize(len, 0);
    Ok(output)
}

#[cfg(all(test, feature = "alloc"))]
#[test]
fn output_exceeding_allocation_limit_returns_error() {
    assert_eq!(
        allocate_output(isize::MAX as usize + 1),
        Err(DecodeError::AllocationFailed)
    );
}

enum Payload<'a> {
    Legacy(&'a [u8]),
    #[cfg(feature = "v2")]
    Delta(&'a [u8]),
}

/// Decoder for MPIC format.
pub struct Decoder<'a, T> {
    blob: &'a [u8],
    info: ImageInfo,
    #[cfg(feature = "v2")]
    version: Version,
    _phantom: PhantomData<T>,
}

impl<'a, T> Decoder<'a, T> {
    /// Create a new decoder from the given MPIC data blob.
    ///
    /// Returns `None` if the data is not a valid MPIC file.
    #[inline]
    pub fn new(blob: &'a [u8]) -> Option<Self> {
        let header = FileHeader::from_bytes(blob)?;
        if !header.is_valid() {
            return None;
        }
        let info = header.info();
        Some(Self {
            blob,
            info,
            #[cfg(feature = "v2")]
            version: header.version(),
            _phantom: PhantomData,
        })
    }

    /// Get the image information (width and height).
    #[inline]
    pub fn info(&self) -> ImageInfo {
        self.info
    }

    /// Decode the MPIC data to a vector of bytes in RGB888 format (3 bytes per pixel).
    ///
    /// Returns an error if the data is invalid or the output cannot be allocated.
    #[cfg(feature = "alloc")]
    pub fn decode(&self) -> Result<alloc::vec::Vec<u8>, DecodeError> {
        self.check_data_len()?;
        let mut vec = allocate_output(self.output_len(3)?)?;
        self.decode_to_slice(&mut vec)?;
        Ok(vec)
    }

    /// Decode to an RGB888 buffer of at least width × height × 3 bytes.
    pub fn decode_to_slice(&self, output: &mut [u8]) -> Result<(), DecodeError> {
        self.decode_pixels::<3>(output)
    }

    /// Decode to RGBA8888 with opaque alpha.
    ///
    /// Returns an error if the data is invalid or the output cannot be allocated.
    #[cfg(feature = "alloc")]
    pub fn decode_rgba(&self) -> Result<alloc::vec::Vec<u8>, DecodeError> {
        self.check_data_len()?;
        let mut vec = allocate_output(self.output_len(4)?)?;
        self.decode_pixels::<4>(&mut vec)?;
        Ok(vec)
    }

    /// Reject blobs too short for their dimensions before allocating a frame.
    /// Every block needs at least a tag and the smallest payload.
    #[cfg(feature = "alloc")]
    fn check_data_len(&self) -> Result<(), DecodeError> {
        let blocks =
            self.info.width().div_ceil(8) as usize * self.info.height().div_ceil(8) as usize;
        let data_len = self.blob.len() - size_of::<FileHeader>();
        if data_len / (1 + chunk::MINIMAL_COMPRESSED_SIZE) < blocks {
            return Err(DecodeError::InvalidData);
        }
        Ok(())
    }

    fn output_len(&self, channels: usize) -> Result<usize, DecodeError> {
        (self.info.width() as usize)
            .checked_mul(self.info.height() as usize)
            .and_then(|pixels| pixels.checked_mul(channels))
            .ok_or(DecodeError::InvalidInput)
    }

    /// Decode into at least width × height RGB565 words in row-major order.
    /// Each native u16 has red in its five most significant bits.
    pub fn decode_to_rgb565(&self, output: &mut [u16]) -> Result<(), DecodeError> {
        let len = self.output_len(1)?;
        let mut rest = output.get_mut(..len).ok_or(DecodeError::InvalidInput)?;
        let mut rows = self.rgb565_rows();
        while !rest.is_empty() {
            let count = rows.decode_next(rest)?;
            rest = &mut rest[count * self.info.width() as usize..];
        }
        Ok(())
    }

    /// Read RGB565 in bands of up to eight rows without allocating a frame.
    ///
    /// ```
    /// # fn draw(decoder: &mpic::Decoder<'_, ()>, send: impl Fn(&[u16])) -> Result<(), mpic::DecodeError> {
    /// let width = decoder.info().width() as usize;
    /// let mut buffer = [0u16; 320 * 8]; // for images up to 320 pixels wide
    /// let mut rows = decoder.rgb565_rows();
    /// loop {
    ///     let count = rows.decode_next(&mut buffer)?;
    ///     if count == 0 { break; }
    ///     send(&buffer[..width * count]);
    /// }
    /// # Ok(()) }
    /// ```
    pub fn rgb565_rows(&self) -> Rgb565Rows<'_, 'a, T> {
        Rgb565Rows {
            decoder: self,
            cursor: size_of::<FileHeader>(),
            y: 0,
        }
    }

    fn decode_pixels<const CHANNELS: usize>(&self, output: &mut [u8]) -> Result<(), DecodeError> {
        if output.len() < self.output_len(CHANNELS)? {
            return Err(DecodeError::InvalidInput);
        }
        let width = self.info.width() as usize;
        let height = self.info.height() as usize;
        let mut cursor = size_of::<FileHeader>();
        for y in (0..height).step_by(8) {
            self.decode_band(&mut cursor, (height - y).min(8), |index, rgb| {
                let dst = (y * width + index) * CHANNELS;
                output[dst..dst + 3].copy_from_slice(&[rgb.r8(), rgb.g8(), rgb.b8()]);
                if CHANNELS == 4 {
                    output[dst + 3] = 255;
                }
            })?;
        }
        Ok(())
    }

    fn decode_band(
        &self,
        cursor: &mut usize,
        height: usize,
        mut write: impl FnMut(usize, MpicRgb666),
    ) -> Result<(), DecodeError> {
        let width = self.info.width() as usize;
        for x in (0..width).step_by(8) {
            let samples = Self::unpack(self.next_chunk(cursor)?)?;
            self.convert(&samples, (width - x).min(8), height, |col, row, rgb| {
                write(row * width + x + col, rgb);
            });
        }
        Ok(())
    }

    fn convert(
        &self,
        samples: &Samples,
        width: usize,
        height: usize,
        mut write: impl FnMut(usize, usize, MpicRgb666),
    ) {
        #[cfg(feature = "v2")]
        let full = self.version == Version::V2;
        #[cfg(not(feature = "v2"))]
        let full = false;
        for y in (0..height).step_by(2) {
            for x in (0..width).step_by(2) {
                let cell = y * 2 + x / 2;
                let (u, v) = (samples[64 + cell], samples[80 + cell]);
                #[cfg(feature = "v2")]
                let chroma = if full {
                    Chroma::full(u, v)
                } else {
                    Chroma::limited(u, v)
                };
                #[cfg(not(feature = "v2"))]
                let chroma = Chroma::limited(u, v);
                for row in y..(y + 2).min(height) {
                    for col in x..(x + 2).min(width) {
                        write(col, row, chroma.rgb(samples[row * 8 + col], full));
                    }
                }
            }
        }
    }

    // Validate the tag even when the renderer will skip the payload.
    fn next_chunk(&self, cursor: &mut usize) -> Result<Payload<'a>, DecodeError> {
        let tag = *self.blob.get(*cursor).ok_or(DecodeError::InvalidData)?;
        let len = match tag {
            0x05..=0x48 | 0x60 => tag,
            #[cfg(feature = "v2")]
            0x85..=0xc7 if self.version == Version::V2 => tag & !delta::FLAG,
            _ => return Err(DecodeError::InvalidData),
        };
        let start = *cursor + 1;
        let src = self.blob[start..]
            .get(..len as usize)
            .ok_or(DecodeError::InvalidData)?;
        *cursor = start + src.len();
        #[cfg(feature = "v2")]
        if tag & delta::FLAG != 0 {
            return Ok(Payload::Delta(src));
        }
        Ok(Payload::Legacy(src))
    }

    /// Decode a legacy payload without the length byte. Delta payloads require the V2 tag.
    pub fn decode_chunk(src: &[u8]) -> Result<Planes, DecodeError> {
        let samples = Self::unpack(Payload::Legacy(src))?;
        Ok((
            samples[..64].try_into().unwrap(),
            demosaic_uv(samples[64..80].try_into().unwrap()),
            demosaic_uv(samples[80..].try_into().unwrap()),
        ))
    }

    fn unpack(payload: Payload<'_>) -> Result<Samples, DecodeError> {
        let mut vec = Vec::<u8, UNCOMPRESSED_SIZE>::new();
        match payload {
            Payload::Legacy(src) => chunk::decompress(src, &mut vec),
            #[cfg(feature = "v2")]
            Payload::Delta(src) => delta::unpack(src, &mut vec),
        }
        .ok_or(DecodeError::InvalidData)?;

        if vec.len() != UNCOMPRESSED_SIZE {
            return Err(DecodeError::InvalidData);
        }
        Ok(vec)
    }
}

/// Sequential RGB565 decoder returned by [`Decoder::rgb565_rows`].
pub struct Rgb565Rows<'d, 'a, T> {
    decoder: &'d Decoder<'a, T>,
    cursor: usize,
    y: usize,
}

impl<T> Rgb565Rows<'_, '_, T> {
    /// Write up to eight tightly packed rows and return the number of rows,
    /// or zero at end of image. Provide width × min(8, remaining rows) words.
    /// On error the cursor stays at the same band. Discard partial output.
    pub fn decode_next(&mut self, output: &mut [u16]) -> Result<usize, DecodeError> {
        let rows = (self.decoder.info.height() as usize - self.y).min(8);
        if rows == 0 {
            return Ok(0);
        }
        if output.len() < rows * self.decoder.info.width() as usize {
            return Err(DecodeError::InvalidInput);
        }
        let mut cursor = self.cursor;
        self.decoder.decode_band(&mut cursor, rows, |index, rgb| {
            output[index] = rgb.into_rgb565();
        })?;
        self.cursor = cursor;
        self.y += rows;
        Ok(rows)
    }
}

#[cfg(feature = "embedded")]
impl<T> OriginDimensions for Decoder<'_, T> {
    #[inline]
    fn size(&self) -> Size {
        self.info().into()
    }
}

#[cfg(feature = "embedded")]
impl<T: PixelColor + From<MpicRgb666>> ImageDrawable for Decoder<'_, T> {
    type Color = T;

    fn draw<D>(&self, target: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Self::Color>,
    {
        let visible = self.bounding_box().intersection(&target.bounding_box());
        let Some(last) = visible.bottom_right() else {
            return Ok(());
        };
        let mut cursor = size_of::<FileHeader>();
        for y in (0..=last.y).step_by(8) {
            for x in (0..self.info.width() as i32).step_by(8) {
                let Ok(payload) = self.next_chunk(&mut cursor) else {
                    return Ok(());
                };
                let block = Rectangle::new(Point::new(x, y), Size::new(8, 8));
                let area = visible.intersection(&block);
                if area.is_zero_sized() {
                    continue;
                }
                let Ok(samples) = Self::unpack(payload) else {
                    return Ok(());
                };
                let mut pixels = [MpicRgb666::new(0, 0, 0); 64];
                self.convert(&samples, 8, 8, |col, row, rgb| pixels[row * 8 + col] = rgb);
                target.fill_contiguous(
                    &area,
                    area.points().map(|point| {
                        let offset = point - block.top_left;
                        pixels[(offset.y * 8 + offset.x) as usize].into()
                    }),
                )?;
            }
        }
        Ok(())
    }

    fn draw_sub_image<D>(&self, target: &mut D, area: &Rectangle) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Self::Color>,
    {
        self.draw(&mut target.translated(-area.top_left).clipped(area))
    }
}

/// Unmosaic the U and V channels
#[inline]
pub(crate) fn demosaic_uv(data: &[u8; 16]) -> [u8; 64] {
    let mut buf = [0u8; 64];
    for y in 0..4 {
        for x in 0..4 {
            let base = y * 16 + x * 2;
            let p = data[y * 4 + x];
            buf[base] = p;
            buf[base + 1] = p;
            buf[base + 8] = p;
            buf[base + 9] = p;
        }
    }
    buf
}
