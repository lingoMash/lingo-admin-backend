//! 验证码图片渲染：背景裁剪、程序化背景、拼图块与 PNG 编码。
//!
//! 纯图像处理，不涉及缓存、限流或挑战生命周期，便于单独测试与调整渲染参数。

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba, RgbaImage};

use crate::error::AppError;

/// 把来源图片居中裁剪并缩放到目标尺寸。
pub(super) fn fit_background(source: DynamicImage, width: u32, height: u32) -> RgbaImage {
    let source = source.to_rgba8();
    let (source_width, source_height) = source.dimensions();
    if source_width == 0 || source_height == 0 || width == 0 || height == 0 {
        return RgbaImage::from_pixel(width.max(1), height.max(1), Rgba([24, 32, 44, 255]));
    }

    let target_aspect = width as f32 / height as f32;
    let source_aspect = source_width as f32 / source_height as f32;
    let (crop_width, crop_height) = if source_aspect > target_aspect {
        (
            (source_height as f32 * target_aspect).round().max(1.0) as u32,
            source_height,
        )
    } else {
        (
            source_width,
            (source_width as f32 / target_aspect).round().max(1.0) as u32,
        )
    };
    let crop_width = crop_width.clamp(1, source_width);
    let crop_height = crop_height.clamp(1, source_height);
    let crop_x = (source_width - crop_width) / 2;
    let crop_y = (source_height - crop_height) / 2;

    let cropped =
        image::imageops::crop_imm(&source, crop_x, crop_y, crop_width, crop_height).to_image();
    let resized = image::imageops::resize(
        &cropped,
        width,
        height,
        image::imageops::FilterType::Lanczos3,
    );
    let mut background = RgbaImage::from_pixel(width, height, Rgba([24, 32, 44, 255]));
    image::imageops::overlay(&mut background, &resized, 0, 0);
    background
}

/// 程序化背景：渐变 + 半透明色块 + 噪点。
pub(super) fn build_background(width: u32, height: u32) -> RgbaImage {
    let mut image = ImageBuffer::new(width, height);
    let top = random_color(70, 220);
    let bottom = random_color(40, 190);
    let horizon = rand::random_range(height / 3..=(height * 2 / 3)).max(1);

    for y in 0..height {
        let t = y as f32 / height.saturating_sub(1).max(1) as f32;
        let base = lerp_color(top, bottom, t);
        for x in 0..width {
            let wave = ((x as f32 / 22.0).sin() * 8.0) as i32;
            let glow = if y < horizon { 12 } else { -8 };
            image.put_pixel(x, y, shift_color(base, wave + glow));
        }
    }

    // 半透明色块：破坏纯渐变，增加模板匹配难度。
    for _ in 0..4 {
        let block_w = rand::random_range((width / 8).max(8)..=(width / 3).max(8));
        let block_h = rand::random_range((height / 8).max(8)..=(height / 3).max(8));
        let block_x = rand::random_range(0..=(width - block_w));
        let block_y = rand::random_range(0..=(height - block_h));
        let color = random_color(60, 230);
        let alpha = rand::random_range(20..=60u8);
        for y in block_y..(block_y + block_h) {
            for x in block_x..(block_x + block_w) {
                blend_pixel(&mut image, x, y, color, alpha);
            }
        }
    }

    // 噪点：数量适中，兼顾干扰效果与 PNG 体积。
    add_noise(&mut image, (width * height / 400).max(60));

    image
}

/// 在图片上叠加随机噪点。
pub(super) fn add_noise(image: &mut RgbaImage, dots: u32) {
    let width = image.width();
    let height = image.height();
    for _ in 0..dots {
        let x = rand::random_range(0..width);
        let y = rand::random_range(0..height);
        let color = random_color(0, 255);
        let alpha = rand::random_range(30..=90u8);
        blend_pixel(image, x, y, color, alpha);
    }
}

/// 从背景抠出带圆角描边的拼图块。
pub(super) fn cut_piece(
    background: &RgbaImage,
    x0: u32,
    y0: u32,
    size: u32,
) -> Result<RgbaImage, AppError> {
    let radius = (size / 6).max(6);
    let mut piece = RgbaImage::new(size, size);

    for y in 0..size {
        for x in 0..size {
            if !inside_rounded(x as i64, y as i64, size as i64, radius as i64) {
                continue;
            }

            let border = !inside_rounded(x as i64 - 1, y as i64, size as i64, radius as i64)
                || !inside_rounded(x as i64 + 1, y as i64, size as i64, radius as i64)
                || !inside_rounded(x as i64, y as i64 - 1, size as i64, radius as i64)
                || !inside_rounded(x as i64, y as i64 + 1, size as i64, radius as i64);
            let pixel = if border {
                Rgba([245, 245, 245, 255])
            } else {
                *background.get_pixel(x0 + x, y0 + y)
            };
            piece.put_pixel(x, y, pixel);
        }
    }

    Ok(piece)
}

/// 在背景上挖出与拼图块对应的暗色缺口。
pub(super) fn darken_hole(image: &mut RgbaImage, x0: u32, y0: u32, size: u32) {
    let radius = (size / 6).max(6);

    for y in 0..size {
        for x in 0..size {
            if !inside_rounded(x as i64, y as i64, size as i64, radius as i64) {
                continue;
            }

            let border = !inside_rounded(x as i64 - 1, y as i64, size as i64, radius as i64)
                || !inside_rounded(x as i64 + 1, y as i64, size as i64, radius as i64)
                || !inside_rounded(x as i64, y as i64 - 1, size as i64, radius as i64)
                || !inside_rounded(x as i64, y as i64 + 1, size as i64, radius as i64);
            let pixel = image.get_pixel_mut(x0 + x, y0 + y);
            if border {
                *pixel = Rgba([250, 250, 250, 255]);
            } else {
                for channel in 0..3 {
                    pixel[channel] = (pixel[channel] as u32 * 55 / 100) as u8;
                }
                pixel[3] = 255;
            }
        }
    }
}

/// 编码为 PNG data URI。
pub(super) fn encode_png(image: &RgbaImage) -> Result<String, AppError> {
    let mut bytes = Vec::new();
    {
        let mut cursor = Cursor::new(&mut bytes);
        DynamicImage::ImageRgba8(image.clone())
            .write_to(&mut cursor, ImageFormat::Png)
            .map_err(|error| AppError::Internal(anyhow::anyhow!("生成验证码图片失败: {error}")))?;
    }
    Ok(format!("data:image/png;base64,{}", BASE64.encode(&bytes)))
}

fn inside_rounded(x: i64, y: i64, size: i64, radius: i64) -> bool {
    if x < 0 || y < 0 || x >= size || y >= size {
        return false;
    }

    let radius = radius.clamp(0, size / 2);
    let dx = if x < radius {
        radius - x
    } else if x >= size - radius {
        x - (size - radius) + 1
    } else {
        0
    };
    let dy = if y < radius {
        radius - y
    } else if y >= size - radius {
        y - (size - radius) + 1
    } else {
        0
    };
    dx * dx + dy * dy <= radius * radius
}

fn random_color(min: u8, max: u8) -> Rgba<u8> {
    Rgba([
        rand::random_range(min..=max),
        rand::random_range(min..=max),
        rand::random_range(min..=max),
        255,
    ])
}

fn lerp_color(from: Rgba<u8>, to: Rgba<u8>, t: f32) -> Rgba<u8> {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).clamp(0.0, 255.0) as u8;
    Rgba([
        mix(from[0], to[0]),
        mix(from[1], to[1]),
        mix(from[2], to[2]),
        255,
    ])
}

fn shift_color(color: Rgba<u8>, delta: i32) -> Rgba<u8> {
    let shift = |value: u8| (value as i32 + delta).clamp(0, 255) as u8;
    Rgba([shift(color[0]), shift(color[1]), shift(color[2]), 255])
}

fn blend_pixel(image: &mut RgbaImage, x: u32, y: u32, color: Rgba<u8>, alpha: u8) {
    if x >= image.width() || y >= image.height() {
        return;
    }

    let pixel = image.get_pixel_mut(x, y);
    let alpha = alpha as u32;
    let inverse = 255 - alpha;
    for channel in 0..3 {
        pixel[channel] =
            ((pixel[channel] as u32 * inverse + color[channel] as u32 * alpha) / 255) as u8;
    }
    pixel[3] = 255;
}
