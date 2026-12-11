use crate::i18n::tr;
use crate::lformat;
use crate::{
    backends::ModelChoice,
    model::Message,
    service::{self, Event},
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

pub const MAX_FILES: usize = 8;
pub const MAX_TOTAL_CHARS: usize = 40_000;
pub fn from_rgba(width: usize, height: usize, bytes: Vec<u8>) -> Result<Attachment, String> {
    let length = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(4))
        .ok_or("Слишком большая картинка в буфере")?;
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || length > 64 * 1024 * 1024
        || bytes.len() != length
    {
        return Err(
            "Картинка в буфере слишком большая или повреждена (до 8192 px и 64 МиБ)".into(),
        );
    }
    let pixels = image::RgbaImage::from_raw(width as u32, height as u32, bytes)
        .ok_or("Не удалось прочитать картинку из буфера")?;
    let opaque = pixels.pixels().all(|p| p.0[3] == 255);
    let picture = image::DynamicImage::ImageRgba8(pixels);
    let mut data = std::io::Cursor::new(vec![]);
    picture
        .write_to(&mut data, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let mut data = data.into_inner();
    let mut mime = "image/png";
    let mut extension = "png";
    if data.len() > 4 * 1024 * 1024 && opaque {
        data.clear();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 90)
            .encode_image(&picture.to_rgb8())
            .map_err(|e| e.to_string())?;
        mime = "image/jpeg";
        extension = "jpg";
    }
    if data.len() > 4 * 1024 * 1024 {
        return Err("Картинка из буфера больше 4 МиБ после кодирования. Скопируйте уменьшенное изображение.".into());
    }
    let mut preview = std::io::Cursor::new(vec![]);
    picture
        .thumbnail(160, 120)
        .write_to(&mut preview, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(Attachment {
        name: format!("Из буфера.{extension}"),
        size: data.len() as u64,
        text: String::new(),
        image_data: Some(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(data)
        )),
        truncated: false,
        preview_png: Some(base64::engine::general_purpose::STANDARD.encode(preview.into_inner())),
    })
}
pub fn start_clipboard(
    chat: u64,
    image: arboard::ImageData<'static>,
    tx: Sender<Event>,
    ctx: eframe::egui::Context,
) {
    std::thread::spawn(move || {
        let result = from_rgba(image.width, image.height, image.bytes.into_owned());
        let (files, errors) = match result {
            Ok(file) => (vec![file], vec![]),
            Err(error) => (vec![], vec![error]),
        };
        service::notify(&tx, &ctx, Event::Attachments(chat, files, errors));
    });
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub size: u64,
    pub text: String,
    #[serde(default)]
    pub image_data: Option<String>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub preview_png: Option<String>,
}
impl Attachment {
    pub fn summary(&self) -> String {
        if self.image_data.is_some() {
            lformat!(
                "Изображение · {:.0} КБ",
                "Image · {:.0} KB",
                self.size as f64 / 1024.0
            )
        } else {
            lformat!(
                "{} симв.{}",
                "{} chars{}",
                self.text.chars().count(),
                if self.truncated {
                    tr(" · частично")
                } else {
                    ""
                }
            )
        }
    }
}
pub fn load(root: &Path, path: &Path) -> Result<Attachment, String> {
    let mut child = Command::new(root.join("runtime/terminal/current/python/python.exe"))
        .arg(root.join("desktop/extract_attachment.py"))
        .arg(path)
        .env("PYTHONUTF8", "1")
        .env("PYTHONNOUSERSITE", "1")
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let out = std::thread::spawn(move || {
        let mut bytes = vec![];
        let _ = stdout.take(8 * 1024 * 1024).read_to_end(&mut bytes);
        bytes
    });
    let err = std::thread::spawn(move || {
        let mut bytes = vec![];
        let _ = stderr.take(8192).read_to_end(&mut bytes);
        bytes
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(45) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Чтение файла заняло больше 45 секунд".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let bytes = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        format!(
            "Не удалось прочитать файл: {}",
            String::from_utf8_lossy(&stderr)
        )
    })?;
    if !status.success() {
        return Err(value["error"]
            .as_str()
            .unwrap_or("Ошибка чтения файла")
            .into());
    }
    let mut attachment: Attachment = serde_json::from_value(value).map_err(|e| e.to_string())?;
    if let Some(data) = &attachment.image_data {
        let encoded = data
            .split_once(',')
            .ok_or("Не удалось прочитать изображение")?
            .1;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|e| e.to_string())?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().map_err(|e| {
            format!("Не удалось открыть изображение (до 8192 px и 64 МиБ при распаковке): {e}")
        })?;
        let preview = image.thumbnail(160, 120);
        let mut png = std::io::Cursor::new(vec![]);
        preview
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        attachment.preview_png =
            Some(base64::engine::general_purpose::STANDARD.encode(png.into_inner()));
    }
    Ok(attachment)
}
pub fn start(
    root: PathBuf,
    chat: u64,
    paths: Vec<PathBuf>,
    tx: Sender<Event>,
    ctx: eframe::egui::Context,
) {
    std::thread::spawn(move || {
        let mut files = vec![];
        let mut errors = vec![];
        for path in paths.into_iter().take(MAX_FILES) {
            match load(&root, &path) {
                Ok(file) => files.push(file),
                Err(e) => errors.push(format!(
                    "{}: {e}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        service::notify(&tx, &ctx, Event::Attachments(chat, files, errors));
    });
}
pub fn request_text(message: &Message) -> String {
    let mut text = message.content.clone();
    for file in &message.attachments {
        if file.image_data.is_some() {
            text.push_str(&format!("\n\n[Изображение: {}]", file.name));
        } else {
            text.push_str(&format!(
                "\n\nФайл {}{}:\n{}",
                serde_json::to_string(&file.name).unwrap(),
                if file.truncated {
                    " (передана только первая часть)"
                } else {
                    ""
                },
                file.text
            ));
        }
    }
    text
}
pub fn turns(messages: &[Message], choice: &ModelChoice) -> Result<Vec<Value>, String> {
    Ok(indexed_turns(messages, choice)?.into_iter().map(|(_, t)| t).collect())
}
/// Request turns paired with the index of the message each came from.
pub fn indexed_turns(messages: &[Message], choice: &ModelChoice) -> Result<Vec<(usize, Value)>, String> {
    let mut turns = vec![];
    for (index, message) in messages.iter().enumerate() {
        if message.content.is_empty() && message.attachments.is_empty() {
            continue;
        }
        let text = request_text(message);
        let images: Vec<_> = message
            .attachments
            .iter()
            .filter_map(|f| f.image_data.as_ref())
            .collect();
        if images.is_empty() {
            turns.push((index, json!({"role":message.role,"content":text})));
        } else {
            if !choice.vision {
                return Err("Выбранная модель не поддерживает изображения. Выберите модель с поддержкой зрения или начните чат без картинок.".into());
            }
            let mut parts = vec![json!({"type":"text","text":text})];
            for data in images {
                parts.push(json!({"type":"image_url","image_url":{"url":data}}));
            }
            turns.push((index, json!({"role":message.role,"content":parts})));
        }
    }
    Ok(turns)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_rgba_preserves_alpha_and_generates_preview() {
        let file = from_rgba(2, 1, vec![255, 0, 0, 128, 0, 255, 0, 255]).unwrap();
        assert!(file.preview_png.is_some());
        assert_eq!(file.name, "Из буфера.png");
        let data = file.image_data.unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data.split_once(',').unwrap().1)
            .unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 128]);
        assert!(from_rgba(8193, 1, vec![]).is_err());
        assert!(from_rgba(2, 2, vec![0; 3]).is_err());
    }
    fn text_file() -> Attachment {
        Attachment {
            name: "заметки.txt".into(),
            size: 12,
            text: "Содержимое документа".into(),
            image_data: None,
            truncated: false,
            preview_png: None,
        }
    }
    #[test]
    fn attachment_only_turns_include_file_contents_and_vision_requires_support() {
        let mut message = Message::new("user", String::new());
        message.attachments.push(text_file());
        let choice = ModelChoice::strata();
        let payload = turns(&[message.clone()], &choice).unwrap();
        assert!(
            payload[0]["content"]
                .as_str()
                .unwrap()
                .contains("Содержимое документа")
        );
        message.attachments[0].image_data = Some("data:image/png;base64,AA==".into());
        assert!(turns(&[message.clone()], &choice).is_err());
        let mut vision = choice;
        vision.vision = true;
        let payload = turns(&[message], &vision).unwrap();
        assert_eq!(payload[0]["content"][1]["type"], "image_url");
        assert_eq!(
            payload[0]["content"][1]["image_url"]["url"],
            "data:image/png;base64,AA=="
        );
    }
    #[test]
    fn real_loader_preserves_unicode_and_decodes_all_image_formats() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        let directory = std::env::temp_dir().join(format!(
            "lcl-attachments-{}-{}",
            std::process::id(),
            crate::model::now()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let text = directory.join("русский.txt");
        std::fs::write(&text, "Привет ".repeat(4000)).unwrap();
        let attachment = load(&root, &text).unwrap();
        assert!(attachment.truncated);
        assert_eq!(attachment.text.chars().count(), 20000);
        assert!(attachment.text.starts_with("Привет"));
        for (extension, format, mime) in [
            ("png", image::ImageFormat::Png, "image/png"),
            ("jpg", image::ImageFormat::Jpeg, "image/jpeg"),
            ("webp", image::ImageFormat::WebP, "image/webp"),
        ] {
            let path = directory.join(format!("картинка.{extension}"));
            let picture = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
                8,
                8,
                image::Rgb([50, 100, 150]),
            ));
            picture.save_with_format(&path, format).unwrap();
            let loaded = load(&root, &path).unwrap();
            assert!(
                loaded
                    .image_data
                    .as_ref()
                    .unwrap()
                    .starts_with(&format!("data:{mime};base64,"))
            );
            assert!(loaded.preview_png.is_some());
            std::fs::remove_file(&path).unwrap();
            let copy: Attachment =
                serde_json::from_str(&serde_json::to_string(&loaded).unwrap()).unwrap();
            assert_eq!(copy.image_data, loaded.image_data);
        }
    }
}
