# CC0 sample images

The photographers published these three works on Wikimedia Commons under
[CC0 1.0 Universal](https://creativecommons.org/publicdomain/zero/1.0/).
The `-v1.png` and `-v2.png` previews are decoded MPIC images. The comparison
JPEGs were encoded directly from the sample PNGs. All are derived from
the three works listed below.

| Sample | Original and photographer | What to inspect |
| --- | --- | --- |
| [sunset.png](sunset.png) · 241×320 | [Sunset over the Sea](https://commons.wikimedia.org/wiki/File:Sunset_over_the_Sea.jpg) by Deshna Subramanian | Gradients in the sky and shadow detail in the waves |
| [clouds.png](clouds.png) · 500×375 | [Landscape with clouds](https://commons.wikimedia.org/wiki/File:Landscape_with_clouds.jpg) by Aammell | Subtle cloud tones and fine detail along the tree line |
| [sunflower.png](sunflower.png) · 498×374 | [Sunflower and bee, closeup](https://commons.wikimedia.org/wiki/File:Sunflower_and_bee,_closeup.jpg) by Poliphilo | Saturated yellows, high-contrast edges and dense texture |

The samples are reduced-resolution decodes of the original JPEGs, saved as
RGB PNGs without cropping. FFmpeg 8.0.1 used `-lowres 2` for the sunset and
sunflower and `-lowres 3` for the clouds. Each image has at least one
dimension that is not divisible by eight, so the legacy encoder writes V1.

To compare the two formats, run these commands from the repository root.

```sh
cargo run -p cli -- images/cc0/sunset.png target/sunset-v1.mpic
cargo run -p cli -- --v2 images/cc0/sunset.png target/sunset-v2.mpic
cargo run -p cli -- target/sunset-v1.mpic target/sunset-v1.png
cargo run -p cli -- target/sunset-v2.mpic target/sunset-v2.png
```
