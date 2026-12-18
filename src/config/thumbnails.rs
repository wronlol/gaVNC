use super::app_data_dir;
use anyhow::Result;
use eframe::egui;
use image::{imageops::FilterType, ImageBuffer, Rgba};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

const THUMB_WIDTH: u32 = 320;
const THUMB_HEIGHT: u32 = 180;

fn thumbnail_path(profile_id: Uuid) -> PathBuf {
    app_data_dir()
        .join("thumbnails")
        .join(format!("{profile_id}.png"))
}

/// Downscales an RGBA framebuffer and saves it as a PNG preview thumbnail.
pub fn save_thumbnail(
    profile_id: Uuid,
    width: u32,
    height: u32,
    rgba_pixels: &[u8],
) -> Result<()> {
    if width == 0 || height == 0 || rgba_pixels.len() < (width * height * 4) as usize {
        return Ok(());
    }
    let path = thumbnail_path(profile_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let img: ImageBuffer<Rgba<u8>, _> =
        ImageBuffer::from_raw(width, height, rgba_pixels.to_vec())
            .ok_or_else(|| anyhow::anyhow!("Invalid framebuffer dimensions"))?;

    let resized = image::imageops::resize(&img, THUMB_WIDTH, THUMB_HEIGHT, FilterType::Triangle);
    resized.save(&path)?;
    Ok(())
}

/// Loads a saved PNG thumbnail into an `egui::ColorImage` for rendering in the Home grid.
pub fn load_thumbnail_image(profile_id: Uuid) -> Option<egui::ColorImage> {
    let path = thumbnail_path(profile_id);
    let dyn_img = image::open(&path).ok()?;
    let rgba = dyn_img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// Deletes a thumbnail file when a profile is removed.
pub fn delete_thumbnail(profile_id: Uuid) {
    let _ = fs::remove_file(thumbnail_path(profile_id));
}
