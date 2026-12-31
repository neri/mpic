use std::{
    fs,
    process::{self, Command},
};

#[test]
fn protects_existing_files_unless_forced() {
    let dir = std::env::temp_dir().join(format!("mpic-cli-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    image::RgbImage::from_pixel(9, 9, image::Rgb([95, 23, 213]))
        .save(dir.join("photo.png"))
        .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cli"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["photo.png"]).status.success());
    fs::write(dir.join("photo.raw"), b"keep").unwrap();
    for (args, file) in [
        (&["photo.mpic"][..], "photo.png"),
        (&["photo.png"][..], "photo.mpic"),
        (&["photo.mpic", "photo.raw"][..], "photo.raw"),
    ] {
        let path = dir.join(file);
        let original = fs::read(&path).unwrap();
        let failed = run(args);
        assert!(!failed.status.success());
        assert!(String::from_utf8_lossy(&failed.stderr).contains("--force"));
        assert_eq!(fs::read(&path).unwrap(), original);
        let mut forced = vec!["--force"];
        forced.extend_from_slice(args);
        assert!(run(&forced).status.success());
    }
    assert_eq!(
        fs::metadata(dir.join("photo.raw")).unwrap().len(),
        9 * 9 * 3
    );
    #[cfg(feature = "v2")]
    for args in [
        ["--force", "--v2", "photo.png"],
        ["--v2", "--force", "photo.png"],
    ] {
        assert!(run(&args).status.success());
        assert_eq!(fs::read(dir.join("photo.mpic")).unwrap()[8], 2);
    }
    // The HDR encoder rejects RGB8. A failed encode must not touch the output.
    assert!(!run(&["photo.png", "photo.hdr"]).status.success());
    assert!(!dir.join("photo.hdr").exists());
    fs::write(dir.join("photo.hdr"), b"keep").unwrap();
    assert!(!run(&["--force", "photo.png", "photo.hdr"]).status.success());
    assert_eq!(fs::read(dir.join("photo.hdr")).unwrap(), b"keep");
    fs::remove_dir_all(dir).unwrap();
}
