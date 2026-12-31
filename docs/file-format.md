# MPIC file format

An MPIC file consists of a 9-byte header followed by one independent chunk per
8×8 pixel block. All versions use 4:2:0 chroma subsampling. V0 and V1 use
limited-range YUV666. V2 uses full-range YUV666 and adds delta packing.
The **file version** selects the color conversion for every block, including
LZ, 6-bit packed and uncompressed blocks.

Earlier experimental V2 files used limited-range samples or a 7-byte delta
header under the same version number. Re-encode them from the original RGB
sources. The version byte alone cannot distinguish those formats.
V0 and V1 files need no conversion.

## File header

All multibyte integers are little-endian. The header contains no padding.

| Byte offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | Magic | `00 6D 70 69` (hex), or `b"\x00mpi"` |
| 4 | 2 | Width | Unsigned, 1–65,535 pixels |
| 6 | 2 | Height | Unsigned, 1–65,535 pixels |
| 8 | 1 | Version | `0`, `1` or `2` |

| Version | Dimensions | Permitted chunk formats |
| --- | --- | --- |
| V0 | Both dimensions must be multiples of 8 | LZ, 6-bit packed, uncompressed |
| V1 | Any valid width and height | Same as V0 |
| V2 | Same as V1 | All V1 formats plus delta packing |

The Rust library's `v2` feature enables V2 decoding and the explicit
`Encoder::encode_v2` and `Encoder::encode_to_writer_v2` entry points.
These always write version 2, even if no block uses delta packing.
The legacy encoder writes V0 when both dimensions are multiples of 8 and V1
otherwise. A decoder without V2 support rejects version 2 at the file header.

## Image data

Chunks follow the header immediately, from left to right and then top to bottom.
The chunk count is `ceil(width / 8) × ceil(height / 8)`. Each chunk expands to
96 unsigned 6-bit samples in the following order. Each plane is row-major.

| Sample offsets | Plane | Dimensions |
| --- | --- | --- |
| 0–63 | Y | 8×8 |
| 64–79 | U | 4×4 |
| 80–95 | V | 4×4 |

Each 2×2 cell stores four Y samples and one shared U/V pair. The reference
encoder averages quantized chroma samples in V0/V1. In V2 it averages
at full precision before quantization. See [color conversion methods](#color-conversion-methods).

For partial blocks, the reference encoder duplicates the last valid column
when the width is odd, then duplicates the last valid row when the height is
odd. It fills remaining positions with the block's top-left sample.
This completes each 2×2 group that intersects the image.

The decoder replicates each U and V sample across its corresponding 2×2 pixels
(nearest neighbor), converts the result to RGB and discards pixels outside the
declared dimensions.

## Chunk layout

A one-byte tag precedes the payload. The payload length excludes the tag.
All tag values below are hexadecimal.

| Tag | Payload bytes | Encoding | Versions |
| --- | ---: | --- | --- |
| `05`–`47` | 5–71 | [LZ](#lz-compression) | All |
| `48` | 72 | [6-bit packed](#6-bit-packing) | All |
| `60` | 96 | Uncompressed, one byte per sample | All |
| `85`–`C7` | 5–71 | [Delta packed](#v2-delta-packing) | V2 only |

For a valid delta tag, the payload length is `tag & 0x7F`. For all other valid
tags, the length equals the tag. Reject reserved tags and truncated payloads.
A reader skipping a block must still account for the tag and its payload.

The reference encoder uses LZ if its payload is shorter than 72 bytes and
6-bit packing otherwise. V2 then tries left and above prediction, in that
order, replacing the current choice only when the new payload is smaller.
This limits emitted chunks to 73 bytes including the tag. The decoder also
accepts the 96-byte uncompressed payload for compatibility.

## LZ compression

Start with an empty dictionary for each chunk. Read tokens until the payload
is exhausted. The dictionary consists of the samples already decoded in this
chunk, including samples from previous planes.

| Token bits, most significant first | Operation |
| --- | --- |
| `00vv_vvvv` | Append the literal sample `v`. |
| `01nn_nnnn 00mm_mmmm` | Copy `n + 3` samples from a distance of `m + 1`. |
| `1nnm_mmmm` | Copy `n + 2` samples from a distance of `m + 1`. |

Copy one sample at a time so that source and destination may overlap.
Reject a missing second byte, nonzero high bits in the second byte of a
two-byte token, a distance beyond the available history, or any result
other than exactly 96 samples.

## 6-bit packing

Pack each four consecutive samples `a, b, c, d` into a 24-bit little-endian
integer. Repeat 24 times to produce 72 bytes.

```text
word = a | (b << 6) | (c << 12) | (d << 18)
```

## V2 delta packing

A delta payload starts with a fixed **5-byte header** followed by twelve
byte-aligned groups of eight samples. The predictor direction applies to the
whole block. Each plane has its own initial prediction. Storing only the high
bits of the initial samples does not lose precision because the first code
in each plane also participates in reconstruction.

### Delta header

Offsets start at the first payload byte, after the tag. Bit 0 is the least
significant bit of each byte. Bit ranges are inclusive.

| Byte | Bits | Field |
| --- | --- | --- |
| 0 | 0–7 | Relative widths of Y groups 0–3, two bits each |
| 1 | 0–7 | Relative widths of Y groups 4–7 |
| 2 | 0–7 | Relative widths of U groups 8–9 and V groups 10–11 |
| 3 | 0 | Direction, 0 for left or 1 for above |
| 3 | 1–2 | Y base width |
| 3 | 3–4 | Shared U/V base width |
| 3 | 5–7 | Top three bits of the first Y sample |
| 4 | 0–3 | Top four bits of the first U sample |
| 4 | 4–7 | Top four bits of the first V sample |

Each Y group covers one row. Each chroma group spans two rows of four
samples. Read the relative widths from low to high bits within each byte.

```text
relative[g] = (header[g >> 2] >> (2 * (g & 3))) & 3
baseY  = (header[3] >> 1) & 3
baseUV = (header[3] >> 3) & 3
width[g] = relative[g] + (g < 8 ? baseY : baseUV)
```

### Group data

A group of width `w` occupies exactly `w` bytes. Read it as a little-endian
integer. For sample `j` in the group, extract
`code = (group >> (w * j)) & ((1 << w) - 1)`.

| Width | Meaning |
| --- | --- |
| 0 | No bytes. All eight codes are implicitly zero. |
| 1–5 | Each code represents a signed prediction error using zigzag encoding. |
| 6 | Each code is an absolute 6-bit sample, including the first sample of a plane. |

The payload length must equal `5 + sum(widths)` and be between 5 and 71
bytes. Reject truncated groups and extra payload bytes.

### Prediction and reconstruction

For width 6, output the absolute code. For widths 0–5, use these initial
predictions for the first sample of each plane.

```text
seedY = ((header[3] >> 5) << 3) | 4
seedU = ((header[4] & 15) << 2) | 2
seedV = ((header[4] >> 4) << 2) | 2
```

For later samples use the decoded neighbor selected by the direction bit.
On the first row use the left neighbor. In the first column use the neighbor
above. Prediction follows the plane's row boundaries and continues across
group boundaries. Never reference a different plane or block.

Apply the following even to the first sample. Reject results outside 0–63.

```text
delta  = (code >> 1) ^ -(code & 1)
sample = prediction + delta
```

### Choosing widths

The encoder maps nonnegative errors to `2 * delta` and negative errors to
`-2 * delta - 1`. For each group, find the smallest width from 0 through 5
that fits all eight codes. If any code needs more than five bits, choose
width 6 and store the eight absolute samples.

Compute `base = max(0, largest_width - 3)` independently for the eight Y
groups and the four combined U/V groups. Raise each width below its base
to that base. Store `width - base` in the header. For example, required Y
widths `[2, 3, 4, 5, 6, 4, 3, 2]` give base 3 and relative widths
`[0, 0, 1, 2, 3, 1, 0, 0]`. Include the extra bytes for widened groups when
comparing compression methods.

### Example chunk

```text
87  02 00 00 40 88  19 00
```

Tag `87` specifies seven payload bytes. The five header bytes select left
prediction, zero base widths, initial predictions Y=20, U=34 and V=34,
and widths `[2, 0, …, 0]`. The two data bytes encode the first eight codes
`[1, 2, 1, 0, 0, 0, 0, 0]`. The first code subtracts one from the Y seed,
giving a first row of `[19, 20, 19, 19, 19, 19, 19, 19]`. All remaining
Y samples are 19 and both chroma planes are constant at 34.

## Color conversion methods

The reference implementation uses signed 32-bit intermediate values,
arithmetic right shifts and integer division that truncates toward zero.
In particular, replacing `/ 256` with `>> 8` changes some negative results.

### V0 and V1 encoding

Convert each RGB888 pixel independently. For each 2×2 cell, sum the four
quantized U values and divide by four, rounding down. Repeat for V.

```text
y = ((66 * r + 129 * g + 25 * b + 128) >> 10) + 4
u = (((-38 * r - 74 * g + 112 * b + 128) / 256) + 128) >> 2
v = (((112 * r - 94 * g - 18 * b + 128) / 256) + 128) >> 2
```

### V0 and V1 decoding

Expand a 6-bit value with `expand(x) = (x << 2) | (x >> 4)`. The reference
encoder always produces Y ≥ 4. The mask below reproduces the decoder's
wrapping subtraction even for smaller Y values.

```text
y = expand((y - 4) & 63)
u = expand(u) - 128
v = expand(v) - 128

r6 = clamp((298 * y + 409 * v + 128) >> 10, 0, 63)
g6 = clamp((298 * y - 100 * u - 208 * v + 128) >> 10, 0, 63)
b6 = clamp((298 * y + 516 * u + 128) >> 10, 0, 63)

r8 = expand(r6)
g8 = expand(g6)
b8 = expand(b6)
```

### V2 encoding

Compute Y separately for each RGB888 pixel. Compute U and V once per 2×2
cell using the sums of the four red, green and blue components, including
replicated edge pixels. Keep the sums at full precision. The shift by 12
combines the fixed-point scale of 1024 with division by four. Adding 2048
rounds to the nearest integer, with ties toward positive infinity.

```text
y = (76 * r + 148 * g + 29 * b + 512) >> 10

R = r00 + r01 + r10 + r11
G = g00 + g01 + g10 + g11
B = b00 + b01 + b10 + b11
u = clamp(32 + ((-43 * R - 83 * G + 126 * B + 2048) >> 12), 0, 63)
v = clamp(32 + ((126 * R - 106 * G - 20 * B + 2048) >> 12), 0, 63)
```

For example, a cell containing red, green, blue and white at full intensity
has Y samples `[19, 37, 7, 63]` and neutral chroma `U = V = 32`.

### V2 decoding

Use the 6-bit samples directly. Neutral chroma is 32. Black and white have
Y values of 0 and 63 respectively.

```text
base = 256 * y + 128
du = u - 32
dv = v - 32

r6 = clamp((base + 359 * dv) >> 8, 0, 63)
g6 = clamp((base - 88 * du - 183 * dv) >> 8, 0, 63)
b6 = clamp((base + 454 * du) >> 8, 0, 63)
```

Both versions of the color transform use the same output conversion.
For RGB888, expand each component with `expand(x) = (x << 2) | (x >> 4)`.
For RGB565, use `(r6 >> 1, g6, b6 >> 1)`.
