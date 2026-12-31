# MPIC

Simple Lossy Compression Image Format for Embedded Platforms

![](images/img_3246.jpg)

- [Repository](https://github.com/neri/mpic)
- [Online API Documents](https://neri.github.io/mpic/mpic/)

## Features

- Simple.
- Lossy compression.
- A typical image compression ratio is somewhere between PNG and JPG.
- Small memory footprint, only a few hundred bytes of stack memory required for decoding.
- Designed for 16bpp color images and supports `embedded-graphics`; add `features = ["embedded"]` to Cargo.toml.
- Support for `no_std`, No `alloc` is needed for decoding.

### Suitability

- Good for:
  - Photographic images
- Not recommended for:
  - Pixel art
  - Grayscale images

### MSRV

- The latest version is recommended whenever possible.

## Example Apps

All three apps read MPIC V0, V1 and V2 files by default.

### `/cli`: Command Line File Converter

- Example of a command line application that converts files in MPIC format and other formats such as PNG to each other

```sh
$ cargo run -p cli INFILE OUTFILE
```

Pass `--v2` to write V2 files. Without the flag, the CLI writes V0 or V1.

```sh
$ cargo run -p cli -- --v2 input.png output.mpic
```

### `/viewer`: Image Viewer

- Example of a GUI application that displays MPIC format files with `embedded-graphics`

```sh
$ cargo run -p viewer -- FILE_NAME
```

### `/inspect`: MPIC File Inspector

Print the file header and list each 8×8 block's pixel coordinates, encoding, payload size and compression ratio.

```sh
$ cargo run -p inspect -- output.mpic
```

`Ratio` shows the payload size as a percentage of the uncompressed 96 bytes, excluding the one-byte tag. For example, a 48-byte payload shows as 50%.

## Other Apps

- [Online Image Viewer](https://nerry.jp/image-viewer/)

----

## How it works

- Divide the image into blocks of 8 x 8 pixels.
- Store one brightness sample per pixel and share color information across each 2×2 group (YUV 4:2:0).
- V0 and V1 use limited-range YUV666. V2 uses the full 6-bit range and rounds the color differences only after averaging.
- Store each block using LZ compression or 6-bit packing. V2 also tries delta packing and keeps the smallest result.
- When decoding, these processes are performed in reverse order.

## Comparison with sample images

The CLI encoded the MPIC samples at `CompressionLevel::Best`. The legacy encoder writes V0 when both dimensions are multiples of 8 and V1 otherwise. Sizes are rounded to the nearest 1,000 bytes.

The V0 previews differ slightly from the current CLI output. The V2 previews show the full-range output.

| Mandrill              | Original Size | Converted PNG Size |                              |
| --------------------- | ------------- | ------------------ | ---------------------------- |
| Original 24bit Bitmap | 197KB         | 155KB              | ![](images/Mandrill-org.png) |
| MPIC V0               | 72KB          | 180KB              | ![](images/Mandrill.png)     |
| MPIC V2               | 52KB          | 178KB              | ![](images/Mandrill-v2.png)  |
| JPEG                  | 40KB          | -                  | ![](images/Mandrill.jpeg)    |

| Parrots               | Original Size | Converted PNG Size |                             |
| --------------------- | ------------- | ------------------ | --------------------------- |
| Original 24bit Bitmap | 197KB         | 105KB              | ![](images/Parrots-org.png) |
| MPIC V0               | 49KB          | 102KB              | ![](images/Parrots.png)     |
| MPIC V2               | 34KB          | 103KB              | ![](images/Parrots-v2.png)  |
| JPEG                  | 21KB          | -                  | ![](images/Parrots.jpeg)    |

| Pepper                | Original Size | Converted PNG Size |                            |
| --------------------- | ------------- | ------------------ | -------------------------- |
| Original 24bit Bitmap | 197KB         | 117KB              | ![](images/Pepper-org.png) |
| MPIC V0               | 58KB          | 116KB              | ![](images/Pepper.png)     |
| MPIC V2               | 40KB          | 117KB              | ![](images/Pepper-v2.png)  |
| JPEG                  | 28KB          | -                  | ![](images/Pepper.jpeg)    |

### CC0 photographs

[Image sources and credits](images/cc0/SOURCES.md) · The CLI generated each comparison JPEG from the same input PNG as the MPIC files.

| Sunset (241×320)      | Original Size | Converted PNG Size |                               |
| --------------------- | ------------- | ------------------ | ----------------------------- |
| Original 24bit Bitmap | 231KB         | 48KB               | ![](images/cc0/sunset.png)    |
| MPIC V1               | 30KB          | 46KB               | ![](images/cc0/sunset-v1.png) |
| MPIC V2               | 24KB          | 49KB               | ![](images/cc0/sunset-v2.png) |
| JPEG                  | 7KB           | -                  | ![](images/cc0/sunset.jpeg)   |

| Clouds (500×375)      | Original Size | Converted PNG Size |                               |
| --------------------- | ------------- | ------------------ | ----------------------------- |
| Original 24bit Bitmap | 563KB         | 192KB              | ![](images/cc0/clouds.png)    |
| MPIC V1               | 109KB         | 216KB              | ![](images/cc0/clouds-v1.png) |
| MPIC V2               | 78KB          | 223KB              | ![](images/cc0/clouds-v2.png) |
| JPEG                  | 23KB          | -                  | ![](images/cc0/clouds.jpeg)   |

| Sunflower (498×374)   | Original Size | Converted PNG Size |                                  |
| --------------------- | ------------- | ------------------ | -------------------------------- |
| Original 24bit Bitmap | 559KB         | 404KB              | ![](images/cc0/sunflower.png)    |
| MPIC V1               | 184KB         | 451KB              | ![](images/cc0/sunflower-v1.png) |
| MPIC V2               | 146KB         | 457KB              | ![](images/cc0/sunflower-v2.png) |
| JPEG                  | 76KB          | -                  | ![](images/cc0/sunflower.jpeg)   |

## File Format

See the [MPIC file format specification](docs/file-format.md) for V0, V1 and V2.

----

## License

MIT

(C) 2023 Nerry
