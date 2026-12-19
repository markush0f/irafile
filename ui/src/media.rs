//! Render the first PDF page or eight sampled frames without launching a viewer.
use std::{os::windows::fs::MetadataExt, path::Path};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Foundation::TimeSpan,
    Media::Editing::{MediaClip, MediaComposition, VideoFramePrecision},
    Storage::{
        StorageFile,
        Streams::{DataReader, IInputStream, InMemoryRandomAccessStream},
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn frame(stream: IInputStream, len: u64) -> Result<image::Frame> {
    if len > 16 << 20 {
        return Err("Oversized preview".into());
    }
    let reader = DataReader::CreateDataReader(&stream)?;
    let count = reader.LoadAsync(len as u32)?.get()?;
    let mut bytes = vec![0; count as usize];
    reader.ReadBytes(&mut bytes)?;
    let mut buffer = image::load_from_memory(&bytes)?.to_rgba8();
    for pixel in buffer.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(image::Frame::from_parts(
        buffer,
        0,
        0,
        image::Delay::from_numer_denom_ms(350, 1),
    ))
}

fn dimensions(width: f32, height: f32, edge: f32) -> (u32, u32) {
    let scale = edge / width.max(height);
    (
        (width * scale).max(1.) as u32,
        (height * scale).max(1.) as u32,
    )
}

pub fn render(path: &Path, pdf: bool) -> Result<gpui::RenderImage> {
    if path.symlink_metadata()?.file_attributes() & 0x400 != 0 {
        return Err("Links disabled".into());
    }
    // SAFETY: Each preview runs on a dedicated thread. All WinRT resources
    // are released inside decode before balancing successful initialization.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let result = decode(path, pdf);
        RoUninitialize();
        result
    }
}
fn decode(path: &Path, pdf: bool) -> Result<gpui::RenderImage> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
    let mut frames = vec![];
    if pdf {
        let document = PdfDocument::LoadFromFileAsync(&file)?.get()?;
        let page = document.GetPage(0)?;
        let size = page.Size()?;
        let (w, h) = dimensions(size.Width, size.Height, 1400.);
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(w)?;
        options.SetDestinationHeight(h)?;
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &options)?
            .get()?;
        frames.push(frame(stream.GetInputStreamAt(0)?, stream.Size()?)?);
    } else {
        let clip = MediaClip::CreateFromFileAsync(&file)?.get()?;
        let props = clip.GetVideoEncodingProperties()?;
        let (w, h) = dimensions(props.Width()? as f32, props.Height()? as f32, 640.);
        let movie = MediaComposition::new()?;
        movie.Clips()?.Append(&clip)?;
        let step = movie.Duration()?.Duration / 8;
        for i in 0..8 {
            let stream = movie
                .GetThumbnailAsync(
                    TimeSpan { Duration: step * i },
                    w as i32,
                    h as i32,
                    VideoFramePrecision::NearestFrame,
                )?
                .get()?;
            frames.push(frame(stream.GetInputStreamAt(0)?, stream.Size()?)?);
        }
    }
    Ok(gpui::RenderImage::new(frames))
}

#[cfg(test)]
#[path = "../../tests/common/avi.rs"]
mod avi;
#[test]
fn sample_avi() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.avi");
    std::fs::write(&path, avi::clip()).unwrap();
    assert_eq!(render(&path, false).unwrap().frame_count(), 8);
}
#[test]
fn first_page() {
    use std::fmt::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.pdf");
    let mut pdf = String::from("%PDF-1.4\n");
    let mut table = String::from("xref\n0 4\n0000000000 65535 f \n");
    for (i, obj) in [
        "/Type /Catalog /Pages 2 0 R",
        "/Type /Pages /Kids [3 0 R] /Count 1",
        "/Type /Page /Parent 2 0 R /MediaBox [0 0 64 64] /Resources << >>",
    ]
    .iter()
    .enumerate()
    {
        writeln!(table, "{:010} 00000 n ", pdf.len()).unwrap();
        writeln!(pdf, "{} 0 obj\n<< {obj} >>\nendobj", i + 1).unwrap();
    }
    let offset = pdf.len();
    writeln!(
        pdf,
        "{table}trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    std::fs::write(&path, pdf).unwrap();
    assert_eq!(render(&path, true).unwrap().frame_count(), 1);
}
