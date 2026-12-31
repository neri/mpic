//! mpic cli sample app

use std::{
    env,
    fs::File,
    io::{Cursor, ErrorKind, Write},
    path::{Path, PathBuf},
    process::exit,
};

enum Format {
    MPic,
    Raw,
    Image(image::ImageFormat),
}

fn main() {
    let mut args = env::args().skip(1).peekable();
    let mut force = false;
    #[cfg(feature = "v2")]
    let mut v2 = false;
    while let Some(arg) = args.peek() {
        match arg.as_str() {
            "--force" => force = true,
            #[cfg(feature = "v2")]
            "--v2" => v2 = true,
            "--" => {
                args.next();
                break;
            }
            _ if arg.starts_with('-') => usage(),
            _ => break,
        }
        args.next();
    }

    let input = match args.next() {
        Some(v) => PathBuf::from(v),
        None => usage(),
    };

    let ext = input.extension().expect("unknown file extention");
    let input_format = match ext {
        _ if ext == mpic::PREFERRED_FILE_EXT => Format::MPic,
        _ => {
            Format::Image(image::ImageFormat::from_extension(ext).expect("unknown file extention"))
        }
    };

    let output = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| match input_format {
            Format::MPic => input.with_extension("png"),
            _ => input.with_extension(mpic::PREFERRED_FILE_EXT),
        });

    if args.next().is_some() {
        usage();
    }
    let ext = output.extension().expect("unknown file extention");
    let output_format = match ext {
        _ if ext == mpic::PREFERRED_FILE_EXT => Format::MPic,
        _ if ext == "raw" => Format::Raw,
        _ => {
            Format::Image(image::ImageFormat::from_extension(ext).expect("unknown file extention"))
        }
    };

    let read_data = std::fs::read(&input).expect("cannot read input");

    let dynamic_image = match input_format {
        Format::Image(format) => image::load_from_memory_with_format(&read_data, format)
            .expect("cannot decode input file"),
        Format::MPic => {
            let decoder = mpic::Decoder::<()>::new(read_data.as_slice()).unwrap();
            let info = decoder.info();
            let raw_image = decoder.decode().unwrap_or_else(|err| {
                eprintln!("{}: cannot decode input file ({err:?})", input.display());
                exit(1);
            });
            image::DynamicImage::ImageRgb8(
                image::RgbImage::from_raw(info.width(), info.height(), raw_image).unwrap(),
            )
        }
        Format::Raw => unreachable!(),
    };

    // Create the destination only after encoding succeeds, so that a failure
    // neither leaves an empty file behind nor truncates an existing one.
    let open = || {
        let result = if force {
            File::create(&output)
        } else {
            File::create_new(&output)
        };
        result.unwrap_or_else(|err| {
            if err.kind() == ErrorKind::AlreadyExists {
                eprintln!(
                    "{} already exists. Use --force to overwrite.",
                    output.display()
                );
            } else {
                eprintln!("{}: {err}", output.display());
            }
            exit(1);
        })
    };
    match output_format {
        Format::Image(format) => {
            let mut encoded = Cursor::new(Vec::new());
            dynamic_image
                .write_to(&mut encoded, format)
                .expect("cannot encode output");
            open()
                .write_all(encoded.get_ref())
                .expect("cannot write output");
        }
        Format::MPic => {
            let rgb = dynamic_image.to_rgb8();
            let raw_image = rgb.as_raw();

            #[cfg(feature = "v2")]
            let encode = if v2 {
                mpic::Encoder::encode_v2
            } else {
                mpic::Encoder::encode2
            };
            #[cfg(not(feature = "v2"))]
            let encode = mpic::Encoder::encode2;
            let output_buf = encode(
                raw_image,
                rgb.width(),
                rgb.height(),
                mpic::lz::CompressionLevel::Best,
            )
            .expect("cannot write output");
            open().write_all(&output_buf).expect("cannot write output");
        }
        Format::Raw => {
            let rgb = dynamic_image.to_rgb8();
            let raw_image = rgb.as_raw();
            open().write_all(&raw_image).expect("cannot write output");
        }
    }
}

fn usage() -> ! {
    let mut args = env::args_os();
    let arg = args.next().unwrap();
    let path = Path::new(&arg);
    let lpc = path.file_name().unwrap();
    let option = if cfg!(feature = "v2") { " [--v2]" } else { "" };
    eprintln!(
        "usage: {} [--force]{option} INFILE [OUTFILE]",
        lpc.to_str().unwrap()
    );
    exit(1);
}
