use mpic::{Decoder, Encoder, FileHeader, Version, lz::CompressionLevel};

#[test]
fn legacy_writer_and_version_gate() {
    for (width, version) in [(8, Version::V0), (7, Version::V1)] {
        let mut blob = Vec::new();
        Encoder::encode_to_writer2(&[0; 192], width, 8, CompressionLevel::Fast, |b| {
            blob.extend_from_slice(b)
        })
        .unwrap();
        assert_eq!(FileHeader::from_bytes(&blob).unwrap().version(), version);
        let mut pixels = [0; 192];
        Decoder::<()>::new(&blob)
            .unwrap()
            .decode_to_slice(&mut pixels)
            .unwrap();
        blob[8] = 2;
        assert_eq!(Decoder::<()>::new(&blob).is_some(), cfg!(feature = "v2"));
        blob[8] = 3;
        assert!(Decoder::<()>::new(&blob).is_none());
    }
}

#[test]
fn legacy_color_fixture() {
    // V1 file captured before adding full-range conversion.
    let fixture = [
        0, 109, 112, 105, 1, 0, 1, 0, 1, 9, 29, 124, 0, 37, 76, 0, 26, 76, 0,
    ];
    let mut encoded = Vec::new();
    Encoder::encode_to_writer2(&[84, 131, 161], 1, 1, CompressionLevel::Best, |b| {
        encoded.extend_from_slice(b)
    })
    .unwrap();
    assert_eq!(encoded, fixture);
    let mut pixel = [0; 3];
    Decoder::<()>::new(&fixture)
        .unwrap()
        .decode_to_slice(&mut pixel)
        .unwrap();
    assert_eq!(pixel, [81, 130, 162]);
}

#[cfg(feature = "v2")]
mod v2 {
    use super::*;
    use mpic::DecodeError;

    fn encode(rgb: &[u8], w: u32, h: u32, level: CompressionLevel) -> Vec<u8> {
        let mut blob = Vec::new();
        Encoder::encode_to_writer_v2(rgb, w, h, level, |b| blob.extend_from_slice(b)).unwrap();
        assert_eq!(
            FileHeader::from_bytes(&blob).unwrap().version(),
            Version::V2
        );
        #[cfg(feature = "alloc")]
        assert_eq!(Encoder::encode_v2(rgb, w, h, level).unwrap(), blob);
        blob
    }

    fn mixed_image() -> Vec<u8> {
        let mut rgb = vec![];
        for y in 0..8 {
            for x in 0..16 {
                let gray = if x < 8 {
                    if (x + y) % 2 == 0 { 0 } else { 255 }
                } else {
                    x * 7 + y * 11
                };
                rgb.extend_from_slice(&[gray; 3]);
            }
        }
        rgb
    }

    #[test]
    fn checkerboard_and_gradient_use_different_codecs() {
        let rgb = mixed_image();
        for level in [
            CompressionLevel::Fast,
            CompressionLevel::Default,
            CompressionLevel::Best,
        ] {
            let blob = encode(&rgb, 16, 8, level);
            assert!((5..72).contains(&blob[9]));
            let second = 10 + blob[9] as usize;
            assert!((0x85..=0xc7).contains(&blob[second]));
            let mut decoded = [0; 384];
            Decoder::<()>::new(&blob)
                .unwrap()
                .decode_to_slice(&mut decoded)
                .unwrap();
            assert_eq!(decoded.as_slice(), reference(&rgb, 16, 8));
        }
    }

    // Evaluate the specification in image coordinates, with unquantized
    // chroma per pixel and a single rounding step per 2x2 group.
    fn reference(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
        let pixel = |x: u32, y: u32| {
            let i = ((y.min(height - 1) * width + x.min(width - 1)) * 3) as usize;
            [rgb[i], rgb[i + 1], rgb[i + 2]].map(i32::from)
        };
        let mut out = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = pixel(x, y);
                let luma = (76 * r + 148 * g + 29 * b + 512) / 1024;
                let (mut u, mut v) = (0, 0);
                for i in 0..4 {
                    let [r, g, b] = pixel((x & !1) + i % 2, (y & !1) + i / 2);
                    u += -43 * r - 83 * g + 126 * b;
                    v += 126 * r - 106 * g - 20 * b;
                }
                let quantize = |n: i32| (n + 2048).div_euclid(4096).clamp(-32, 31);
                let (u, v) = (quantize(u), quantize(v));
                for offset in [359 * v, -88 * u - 183 * v, 454 * u] {
                    let c = (luma + (offset + 128).div_euclid(256)).clamp(0, 63) as u8;
                    out.push(c * 4 + c / 16);
                }
            }
        }
        out
    }

    #[test]
    fn neutral_ramp_covers_all_64_levels() {
        let ramp: Vec<_> = (0..=255u8).flat_map(|x| [x; 3]).collect();
        let blob = encode(&ramp, 256, 1, CompressionLevel::Fast);
        let mut pixels = vec![0; ramp.len()];
        Decoder::<()>::new(&blob)
            .unwrap()
            .decode_to_slice(&mut pixels)
            .unwrap();
        let mut levels = Vec::new();
        for &[r, g, b] in pixels.as_chunks::<3>().0 {
            assert_eq!([r, g, b], [r; 3]);
            levels.push(r);
        }
        levels.dedup();
        assert_eq!(
            levels,
            (0..64u8).map(|c| c * 4 + c / 16).collect::<Vec<_>>()
        );
    }

    #[test]
    fn partial_blocks_match_full_range_reference() {
        let mut seed = 1u32;
        for w in 1..=17 {
            for h in 1..=17 {
                let rgb: Vec<_> = (0..3 * w * h)
                    .map(|_| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        (seed >> 24) as u8
                    })
                    .collect();
                let new = encode(&rgb, w, h, CompressionLevel::Fast);
                let expected = reference(&rgb, w, h);
                let mut actual = vec![0; rgb.len()];
                let dec = Decoder::<()>::new(&new).unwrap();
                dec.decode_to_slice(&mut actual).unwrap();
                assert_eq!(actual, expected);
                #[cfg(feature = "alloc")]
                for (rgba, rgb) in dec
                    .decode_rgba()
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(expected.as_chunks::<3>().0)
                {
                    assert_eq!(&rgba[..3], rgb);
                    assert_eq!(rgba[3], 255);
                }
            }
        }
    }

    #[test]
    fn rejects_bad_delta_chunks() {
        let decode = |version: u8, tag: u8, payload: &[u8]| {
            let mut blob = b"\0mpi\x08\0\x08\0".to_vec();
            blob.extend([version, tag]);
            blob.extend_from_slice(payload);
            Decoder::<()>::new(&blob)
                .unwrap()
                .decode_to_slice(&mut [0; 192])
        };
        let invalid = Err(DecodeError::InvalidData);
        assert_eq!(decode(2, 0x85, &[0; 5]), Ok(()));
        assert_eq!(decode(1, 0x85, &[0; 5]), invalid);
        assert_eq!(decode(2, 0x84, &[0; 4]), invalid);
        assert_eq!(decode(2, 0x86, &[0; 5]), invalid);
        assert_eq!(decode(2, 0x86, &[0; 6]), invalid); // trailing byte
        assert_eq!(decode(2, 0x85, &[0, 0, 0, 2, 0]), invalid); // missing Y data
        assert_eq!(decode(2, 0x85, &[0, 0, 0, 8, 0]), invalid); // missing UV data
        // Y starts at 4. Deltas -4 and -1 would produce a negative sample.
        assert_eq!(decode(2, 0x88, &[3, 0, 0, 0, 0, 15, 0, 0]), invalid);
        assert_eq!(decode(2, 0xc8, &[0; 72]), invalid);
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn draw_mixed_image() {
        use embedded_graphics::{mock_display::MockDisplay, pixelcolor::Rgb888, prelude::*};
        // Exercise both the complete and cropped draw paths.
        let data = encode(&mixed_image(), 15, 8, CompressionLevel::Fast);
        let dec = Decoder::<Rgb888>::new(&data).unwrap();
        let mut display = MockDisplay::new();
        dec.draw(&mut display).unwrap();
        let mut pixels = [0; 15 * 8 * 3];
        dec.decode_to_slice(&mut pixels).unwrap();
        for (i, p) in pixels.as_chunks::<3>().0.iter().enumerate() {
            assert_eq!(
                display.get_pixel(Point::new((i % 15) as i32, (i / 15) as i32)),
                Some(Rgb888::new(p[0], p[1], p[2]))
            );
        }
    }
}
