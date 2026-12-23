use image::{
    ExtendedColorType, RgbaImage,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::{self, FilterType},
};
use std::{env, fs, path::PathBuf};

/// Trim transparent padding so the logo fills Windows icon slots without stretching.
fn fit_square(logo: &RgbaImage) -> RgbaImage {
    let (mut min_x, mut min_y) = (logo.width(), logo.height());
    let (mut max_x, mut max_y) = (0u32, 0u32);
    for (x, y, px) in logo.enumerate_pixels() {
        if px.0[3] > 8 {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if min_x > max_x || min_y > max_y {
        return logo.clone();
    }
    let w = max_x - min_x + 1;
    let h = max_y - min_y + 1;
    let side = (w.max(h) * 106).div_ceil(100);
    let mut square = RgbaImage::new(side, side);
    let cropped = imageops::crop_imm(logo, min_x, min_y, w, h);
    imageops::replace(
        &mut square,
        &*cropped,
        i64::from((side - w) / 2),
        i64::from((side - h) / 2),
    );
    square
}

fn main() {
    let logo_path = "../ira-files.png";
    println!("cargo:rerun-if-changed={logo_path}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Missing Cargo output directory"));
    let logo = fit_square(
        &image::open(logo_path)
            .expect("Unable to read the executable logo")
            .into_rgba8(),
    );
    let frames: Vec<_> = [16, 24, 32, 48, 64, 128, 256]
        .into_iter()
        .map(|size| {
            let frame = imageops::resize(&logo, size, size, FilterType::Lanczos3);
            IcoFrame::as_png(frame.as_raw(), size, size, ExtendedColorType::Rgba8)
                .expect("Unable to encode an icon frame")
        })
        .collect();
    let icon = out.join("irafiles.ico");
    IcoEncoder::new(fs::File::create(&icon).expect("Unable to create the icon"))
        .encode_images(&frames)
        .expect("Unable to write the icon");
    let resource = out.join("irafiles.rc");
    let icon_path = icon.display().to_string().replace('\\', "\\\\");
    fs::write(&resource, format!("1 ICON \"{icon_path}\"\n"))
        .expect("Unable to write the resource");
    embed_resource::compile_for(resource, ["irafiles-ui"], embed_resource::NONE)
        .manifest_required()
        .expect("Unable to embed the executable icon");
}
