use mpic::{DecodeError, Decoder, Encoder, lz::CompressionLevel};

fn images(w: usize, h: usize) -> Vec<Vec<u8>> {
    let rgb: Vec<_> = (0..w * h * 3).map(|i| (i * 37 + i / 11) as u8).collect();
    let mut legacy = Vec::new();
    Encoder::encode_to_writer2(&rgb, w as u32, h as u32, CompressionLevel::Fast, |b| {
        legacy.extend_from_slice(b)
    })
    .unwrap();
    #[cfg(feature = "v2")]
    {
        let mut v2 = Vec::new();
        Encoder::encode_to_writer_v2(&rgb, w as u32, h as u32, CompressionLevel::Fast, |b| {
            v2.extend_from_slice(b)
        })
        .unwrap();
        vec![legacy, v2]
    }
    #[cfg(not(feature = "v2"))]
    vec![legacy]
}

#[test]
fn rgb565_matches_rgb888_and_streams_partial_bands() {
    for (w, h) in [(1, 1), (16, 16), (13, 19), (17, 7)] {
        for blob in images(w, h) {
            let decoder = Decoder::<()>::new(&blob).unwrap();
            let mut rgb = vec![0; w * h * 3];
            decoder.decode_to_slice(&mut rgb).unwrap();
            let expected: Vec<u16> = rgb
                .chunks_exact(3)
                .map(|p| {
                    ((p[0] as u16 >> 3) << 11) | ((p[1] as u16 >> 2) << 5) | (p[2] as u16 >> 3)
                })
                .collect();
            let mut out = vec![0; w * h + 1];
            assert_eq!(
                decoder.decode_to_rgb565(&mut out[..w * h - 1]),
                Err(DecodeError::InvalidInput)
            );
            decoder.decode_to_rgb565(&mut out).unwrap();
            assert_eq!(&out[..w * h], expected);
            assert_eq!(out[w * h], 0);
            let mut rows = decoder.rgb565_rows();
            for band in expected.chunks(w * 8) {
                let mut buf = vec![0; band.len()];
                assert_eq!(
                    rows.decode_next(&mut buf[..band.len() - 1]),
                    Err(DecodeError::InvalidInput)
                );
                assert_eq!(rows.decode_next(&mut buf), Ok(band.len() / w));
                assert_eq!(buf, band);
            }
            assert_eq!(rows.decode_next(&mut []), Ok(0));
        }
    }
}

#[test]
fn truncated_last_band_is_an_error() {
    for mut blob in images(13, 9) {
        blob.pop();
        let decoder = Decoder::<()>::new(&blob).unwrap();
        let mut buf = [0; 13 * 9];
        assert_eq!(
            decoder.decode_to_rgb565(&mut buf),
            Err(DecodeError::InvalidData)
        );
        let mut rows = decoder.rgb565_rows();
        assert_eq!(rows.decode_next(&mut buf), Ok(8));
        for _ in 0..2 {
            assert_eq!(rows.decode_next(&mut buf), Err(DecodeError::InvalidData));
        }
    }
}

#[cfg(feature = "alloc")]
#[test]
fn oversized_dimensions_are_rejected_before_allocation() {
    // A header alone must not trigger a multi-gigabyte allocation.
    let blob = b"\0mpi\xff\xff\xff\xff\x01";
    let decoder = Decoder::<()>::new(blob).unwrap();
    assert_eq!(decoder.decode(), Err(DecodeError::InvalidData));
    assert_eq!(decoder.decode_rgba(), Err(DecodeError::InvalidData));
}

#[cfg(all(feature = "alloc", feature = "v2"))]
#[test]
fn smallest_possible_blocks_are_accepted() {
    // Two blocks (9x8) of five-byte delta payloads sit exactly on the limit.
    let mut blob = b"\0mpi\x09\0\x08\0\x02".to_vec();
    for _ in 0..2 {
        blob.extend([0x85, 0, 0, 0, 0, 0]);
    }
    let decode = |blob: &[u8]| Decoder::<()>::new(blob).unwrap().decode();
    assert_eq!(decode(&blob).unwrap().len(), 9 * 8 * 3);
    blob.pop();
    assert_eq!(decode(&blob), Err(DecodeError::InvalidData));
}

#[cfg(feature = "embedded")]
#[test]
fn offscreen_chunk_tags_are_checked_before_skipping() {
    use embedded_graphics::{
        image::Image, mock_display::MockDisplay, pixelcolor::Rgb888, prelude::*,
    };

    for version in 0..=mpic::Version::CURRENT.0 {
        for tag in 0..=u8::MAX {
            let mut blob = b"\0mpi\x10\0\x08\0".to_vec();
            blob.extend([version, tag]);
            // Supply the full advertised length so truncation cannot mask an invalid tag.
            let len = if version == 2 { tag & 0x7f } else { tag };
            blob.resize(blob.len() + len as usize, 0);
            // The second block is visible and always valid.
            blob.push(0x60);
            blob.extend([32; 96]);

            let decoder = Decoder::<Rgb888>::new(&blob).unwrap();
            let mut display = MockDisplay::new();
            Image::new(&decoder, Point::new(-8, 0))
                .draw(&mut display)
                .unwrap();
            let valid =
                matches!(tag, 5..=72 | 96) || (version == 2 && (0x85..=0xc7).contains(&tag));
            assert_eq!(
                display.get_pixel(Point::zero()).is_some(),
                valid,
                "V{version}, tag {tag:#04x}"
            );
        }
    }
}

#[cfg(feature = "embedded")]
#[test]
fn translated_image_draws_exact_visible_pixels() {
    use embedded_graphics::{
        image::Image, mock_display::MockDisplay, pixelcolor::Rgb888, prelude::*,
    };
    for blob in images(65, 65) {
        let decoder = Decoder::<Rgb888>::new(&blob).unwrap();
        let mut rgb = vec![0; 65 * 65 * 3];
        decoder.decode_to_slice(&mut rgb).unwrap();
        for (dx, dy) in [
            (0, 0),
            (4, 4),
            (8, 8),
            (9, -5),
            (-3, 11),
            (64, 0),
            (-65, 0),
            (63, 63),
        ] {
            let mut display = MockDisplay::new();
            Image::new(&decoder, Point::new(dx, dy))
                .draw(&mut display)
                .unwrap();
            for point in display.bounding_box().points() {
                let (x, y) = (point.x - dx, point.y - dy);
                let expected = ((0..65).contains(&x) && (0..65).contains(&y)).then(|| {
                    let i = ((y * 65 + x) * 3) as usize;
                    Rgb888::new(rgb[i], rgb[i + 1], rgb[i + 2])
                });
                assert_eq!(
                    display.get_pixel(point),
                    expected,
                    "offset ({dx},{dy}) at {point:?}"
                );
            }
        }
    }
}
