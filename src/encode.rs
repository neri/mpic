use crate::lz::CompressionLevel;
use crate::{chunk::UNCOMPRESSED_SIZE, color::*, *};
use heapless::Vec;

/// Encoder for MPIC format.
pub struct Encoder;

impl Encoder {
    #[deprecated(note = "Use `encode2` instead, which allows specifying the compression level.")]
    #[cfg(feature = "alloc")]
    #[inline]
    pub fn encode(
        data: &[u8],
        width: u32,
        height: u32,
    ) -> Result<alloc::vec::Vec<u8>, EncodeError> {
        let mut vec = alloc::vec::Vec::new();
        Self::encode_to_writer2(data, width, height, CompressionLevel::Default, |v| {
            vec.extend_from_slice(v)
        })
        .map(|_| vec)
    }

    #[deprecated(
        note = "Use `encode_to_writer2` instead, which allows specifying the compression level."
    )]
    #[inline]
    pub fn encode_to_writer<F>(
        data: &[u8],
        width: u32,
        height: u32,
        writer: F,
    ) -> Result<(), EncodeError>
    where
        F: FnMut(&[u8]),
    {
        Self::encode_to_writer2(data, width, height, CompressionLevel::Default, writer)
    }

    /// Encode the image data to a vector of bytes.
    ///
    /// The input data should be in RGB888 format (3 bytes per pixel).
    #[cfg(feature = "alloc")]
    #[inline]
    pub fn encode2(
        data: &[u8],
        width: u32,
        height: u32,
        level: CompressionLevel,
    ) -> Result<alloc::vec::Vec<u8>, EncodeError> {
        let mut vec = alloc::vec::Vec::new();
        Self::encode_to_writer2(data, width, height, level, |v| vec.extend_from_slice(v))
            .map(|_| vec)
    }

    /// Encode the image data to a writer function.
    ///
    /// The input data should be in RGB888 format (3 bytes per pixel).
    pub fn encode_to_writer2<F>(
        data: &[u8],
        width: u32,
        height: u32,
        level: CompressionLevel,
        writer: F,
    ) -> Result<(), EncodeError>
    where
        F: FnMut(&[u8]),
    {
        let header = FileHeader::new(width, height).ok_or(EncodeError::InvalidInput)?;
        Self::encode_image(data, header, level, writer)
    }

    /// Encode RGB888 as full-range V2, choosing the smallest payload per 8×8 block.
    /// The compression level controls the LZ search. Ties prefer legacy coding.
    #[cfg(all(feature = "v2", feature = "alloc"))]
    pub fn encode_v2(
        data: &[u8],
        width: u32,
        height: u32,
        level: CompressionLevel,
    ) -> Result<alloc::vec::Vec<u8>, EncodeError> {
        let mut vec = alloc::vec::Vec::new();
        Self::encode_to_writer_v2(data, width, height, level, |v| vec.extend_from_slice(v))?;
        Ok(vec)
    }

    /// Stream full-range V2 from RGB888. Without `alloc`, all levels use the fast LZ search.
    #[cfg(feature = "v2")]
    pub fn encode_to_writer_v2<F: FnMut(&[u8])>(
        data: &[u8],
        width: u32,
        height: u32,
        level: CompressionLevel,
        writer: F,
    ) -> Result<(), EncodeError> {
        let mut header = FileHeader::new(width, height).ok_or(EncodeError::InvalidInput)?;
        header.version = Version::V2;
        Self::encode_image(data, header, level, writer)
    }

    fn encode_image<F: FnMut(&[u8])>(
        data: &[u8],
        header: FileHeader,
        level: CompressionLevel,
        mut writer: F,
    ) -> Result<(), EncodeError> {
        let width = header.info().width() as usize;
        let height = header.info().height() as usize;
        if data.len() / 3 < width * height {
            return Err(EncodeError::InvalidInput);
        }
        writer(header.bytes());
        for y in (0..height).step_by(8) {
            for x in (0..width).step_by(8) {
                let offset = (y * width + x) * 3;
                let samples = Self::read_block(
                    &data[offset..],
                    width,
                    (width - x).min(8),
                    (height - y).min(8),
                    header.version(),
                );
                let (tag, block) = Self::encode_block(&samples, level, header.version());
                writer(&[tag]);
                writer(&block);
            }
        }
        Ok(())
    }

    #[inline]
    fn read_block(
        data: &[u8],
        width: usize,
        w7: usize,
        h7: usize,
        _version: Version,
    ) -> [u8; UNCOMPRESSED_SIZE] {
        #[cfg(feature = "v2")]
        if _version == Version::V2 {
            return Self::read_full_range(data, width, w7, h7);
        }

        let w1 = w7 & 1;
        let h1 = h7 & 1;

        let mut buf_y = [0; 64];
        let mut buf_u = [0; 64];
        let mut buf_v = [0; 64];
        for y7 in 0..h7 {
            for x7 in 0..w7 {
                let index = y7 * 8 + x7;
                let offset = (y7 * width + x7) * 3;
                let r = data[offset];
                let g = data[offset + 1];
                let b = data[offset + 2];
                let yuv = MpicYuv666::from_rgb(MpicRgb888::new(r, g, b));
                buf_y[index] = yuv.y;
                buf_u[index] = yuv.u;
                buf_v[index] = yuv.v;
            }
            if w1 > 0 {
                let index = y7 * 8 + w7;
                buf_y[index] = buf_y[index - 1];
                buf_u[index] = buf_u[index - 1];
                buf_v[index] = buf_v[index - 1];
            }
            for x7 in w7 + w1..8 {
                let index = y7 * 8 + x7;
                buf_y[index] = buf_y[0];
                buf_u[index] = buf_u[0];
                buf_v[index] = buf_v[0];
            }
        }
        if h1 > 0 {
            for x7 in 0..8 {
                let index_l = h7 * 8 + x7;
                let index_r = index_l - 8;
                buf_y[index_l] = buf_y[index_r];
                buf_u[index_l] = buf_u[index_r];
                buf_v[index_l] = buf_v[index_r];
            }
        }
        for y7 in h7 + h1..8 {
            for x7 in 0..8 {
                let index = y7 * 8 + x7;
                buf_y[index] = buf_y[0];
                buf_u[index] = buf_u[0];
                buf_v[index] = buf_v[0];
            }
        }

        Self::legacy_samples(&buf_y, &buf_u, &buf_v)
    }

    #[cfg(feature = "v2")]
    fn read_full_range(
        data: &[u8],
        stride: usize,
        width: usize,
        height: usize,
    ) -> [u8; UNCOMPRESSED_SIZE] {
        let mut samples = [0; UNCOMPRESSED_SIZE];
        let pixel = |x: usize, y: usize| {
            let i = (y * stride + x) * 3;
            MpicRgb888::new(data[i], data[i + 1], data[i + 2])
        };
        for y in (0..8).step_by(2) {
            for x in (0..8).step_by(2) {
                // Replicate odd edges inside a cell. Entirely padded cells
                // use the block's top-left pixel, as in V1.
                let cell = if x >= width || y >= height {
                    [pixel(0, 0); 4]
                } else {
                    let right = (x + 1).min(width - 1);
                    let bottom = (y + 1).min(height - 1);
                    [
                        pixel(x, y),
                        pixel(right, y),
                        pixel(x, bottom),
                        pixel(right, bottom),
                    ]
                };
                let (luma, u, v) = full_range_cell(cell);
                let i = y * 8 + x;
                samples[i..i + 2].copy_from_slice(&luma[..2]);
                samples[i + 8..i + 10].copy_from_slice(&luma[2..]);
                let uv = y / 2 * 4 + x / 2;
                samples[64 + uv] = u;
                samples[80 + uv] = v;
            }
        }
        samples
    }

    /// Encode a single chunk of YUV data to MPIC format. (intend for internal use)
    pub fn encode_chunk(
        buf_y: &[u8; 64],
        buf_u: &[u8; 64],
        buf_v: &[u8; 64],
        level: CompressionLevel,
    ) -> Vec<u8, 128> {
        Self::encode_block(
            &Self::legacy_samples(buf_y, buf_u, buf_v),
            level,
            Version::V1,
        )
        .1
    }

    fn legacy_samples(
        buf_y: &[u8; 64],
        buf_u: &[u8; 64],
        buf_v: &[u8; 64],
    ) -> [u8; UNCOMPRESSED_SIZE] {
        let mut buf = [0; UNCOMPRESSED_SIZE];
        let (u, v) = mosaic_uv(buf_u, buf_v);
        buf[..64].copy_from_slice(buf_y);
        buf[64..80].copy_from_slice(&u);
        buf[80..].copy_from_slice(&v);
        buf
    }

    fn encode_block(
        buf: &[u8; UNCOMPRESSED_SIZE],
        level: CompressionLevel,
        _version: Version,
    ) -> (u8, Vec<u8, 128>) {
        let mut vec = Vec::new();
        chunk::compress(buf, &mut vec, level);
        #[cfg(feature = "v2")]
        if _version == Version::V2 && delta::try_improve(buf, &mut vec) {
            return (delta::FLAG | vec.len() as u8, vec);
        }
        (vec.len() as u8, vec)
    }
}

/// Mosaic the U and V channels.
pub(crate) fn mosaic_uv(buf_u: &[u8; 64], buf_v: &[u8; 64]) -> ([u8; 16], [u8; 16]) {
    let mut out_u = [0u8; 16];
    let mut out_v = [0u8; 16];

    for y in 0..4 {
        for x in 0..4 {
            let base = y * 16 + x * 2;

            let u0 = buf_u[base] as usize;
            let u1 = buf_u[base + 1] as usize;
            let u2 = buf_u[base + 8] as usize;
            let u3 = buf_u[base + 9] as usize;

            let v0 = buf_v[base] as usize;
            let v1 = buf_v[base + 1] as usize;
            let v2 = buf_v[base + 8] as usize;
            let v3 = buf_v[base + 9] as usize;

            let base = y * 4 + x;
            out_u[base] = ((u0 + u1 + u2 + u3) / 4) as u8;
            out_v[base] = ((v0 + v1 + v2 + v3) / 4) as u8;
        }
    }

    (out_u, out_v)
}
