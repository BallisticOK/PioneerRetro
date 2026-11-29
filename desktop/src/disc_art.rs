use crate::library::Track;
use eframe::egui::{self, Color32, TextureHandle};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};

/// A locally generated, deterministic printable CD label. No external artwork service.
#[derive(Clone)]
pub struct DiscArt {
    pub texture: TextureHandle,
    pub title: String,
    pub subtitle: String,
    pub details: String,
    pub catalogue: String,
}

fn dominant(values: &BTreeMap<String, usize>) -> Option<&str> {
    values
        .iter()
        .max_by_key(|(_, count)| *count)
        .map(|(name, _)| name.as_str())
}
fn count(map: &mut BTreeMap<String, usize>, value: &str) {
    let value = value.trim();
    if !value.is_empty() && !value.to_ascii_lowercase().starts_with("unknown ") {
        *map.entry(value.to_owned()).or_default() += 1;
    }
}

struct Label {
    title: String,
    subtitle: String,
    details: String,
    catalogue: String,
    seed: [u8; 32],
    covers: Vec<image::RgbImage>,
}
impl Label {
    fn from_tracks(name: &str, paths: &[String], tracks: &[Track]) -> Self {
        let by_path: HashMap<_, _> = tracks.iter().map(|t| (t.path.as_str(), t)).collect();
        let mut hash = Sha256::new();
        hash.update(name.as_bytes());
        let (mut artists, mut albums, mut genres, mut formats) = (
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
        );
        let mut covers: BTreeMap<[u8; 32], (usize, &[u8])> = BTreeMap::new();
        let mut years = Vec::new();
        let mut duration = 0.0_f32;
        for path in paths {
            if let Some(t) = by_path.get(path.as_str()) {
                for value in [
                    &t.title,
                    &t.artist,
                    &t.album,
                    &t.album_artist,
                    &t.genre,
                    &t.format,
                ] {
                    hash.update((value.len() as u64).to_le_bytes());
                    hash.update(value.as_bytes());
                }
                for value in [
                    t.year,
                    t.number,
                    t.disc,
                    t.bitrate,
                    t.sample_rate,
                    t.duration.to_bits(),
                ] {
                    hash.update(value.to_le_bytes());
                }
                count(
                    &mut artists,
                    if t.album_artist.trim().is_empty() {
                        &t.artist
                    } else {
                        &t.album_artist
                    },
                );
                count(&mut albums, &t.album);
                count(&mut genres, &t.genre);
                count(&mut formats, &t.format);
                if t.year > 0 {
                    years.push(t.year);
                }
                if t.duration.is_finite() && t.duration > 0. {
                    duration += t.duration;
                }
                if !t.art.is_empty() {
                    let key: [u8; 32] = Sha256::digest(&t.art).into();
                    hash.update(key);
                    covers
                        .entry(key)
                        .and_modify(|v| v.0 += 1)
                        .or_insert((1, &t.art));
                }
            } else {
                let filename = std::path::Path::new(path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                hash.update(filename.as_bytes());
            }
        }
        let seed: [u8; 32] = hash.finalize().into();
        let mut ranked: Vec<_> = covers.into_iter().collect();
        ranked.sort_by_key(|(key, (frequency, _))| (std::cmp::Reverse(*frequency), *key));
        let covers = ranked
            .into_iter()
            .filter_map(|(_, (_, bytes))| image::load_from_memory(bytes).ok())
            .take(6)
            .map(|im| {
                im.resize_to_fill(192, 192, image::imageops::FilterType::Triangle)
                    .to_rgb8()
            })
            .collect();
        let artist = if artists.len() > 1 {
            format!("{} ARTISTS", artists.len())
        } else {
            dominant(&artists).unwrap_or("CUSTOM COLLECTION").to_owned()
        };
        let subtitle = match (albums.len(), dominant(&albums), dominant(&genres)) {
            (1, Some(album), _) if album != name => format!("{artist} / {album}"),
            (_, _, Some(genre)) => format!("{artist} / {genre}"),
            _ => artist,
        };
        let year = match (years.iter().min(), years.iter().max()) {
            (Some(a), Some(b)) if a != b => format!("{a}-{b}"),
            (Some(a), _) => a.to_string(),
            _ => String::new(),
        };
        let format = if formats.len() > 1 {
            "MIXED"
        } else {
            dominant(&formats).unwrap_or("AUDIO")
        };
        let details = format!(
            "{:02} TRK  /  {}:{:02}  /  {format}",
            paths.len(),
            duration as u64 / 60,
            duration as u64 % 60
        );
        let catalogue = format!(
            "{}  R06-{:02X}{:02X}{:02X}",
            year, seed[0], seed[1], seed[2]
        );
        Self {
            title: name.to_owned(),
            subtitle,
            details,
            catalogue,
            seed,
            covers,
        }
    }
    fn pixels(&self, size: usize) -> Vec<Color32> {
        let hue = u16::from_le_bytes([self.seed[0], self.seed[1]]) as f32 / 65536.;
        let mut pixels = Vec::with_capacity(size * size);
        for py in 0..size {
            for px in 0..size {
                let x = (px as f32 + 0.5) / size as f32 * 2. - 1.;
                let y = (py as f32 + 0.5) / size as f32 * 2. - 1.;
                let r = x.hypot(y);
                let angle = y.atan2(x);
                let sector = (angle / std::f32::consts::TAU + 0.5).rem_euclid(1.);
                let wave = (angle * (3. + (self.seed[2] % 5) as f32) + r * 12.).sin() * 0.5 + 0.5;
                let lines = ((r * 42. + angle * 0.6).sin().abs()).powf(18.);
                let foil = ((x * 19. + y * 12.).sin().abs()).powf(24.);
                let base = Color32::from(egui::ecolor::Hsva::new(
                    (hue + 0.18 * wave + 0.08 * r).fract(),
                    0.70,
                    0.32 + wave * 0.30 + lines * 0.09 + foil * 0.07,
                    1.,
                ));
                let mut rgb = [base.r() as f32, base.g() as f32, base.b() as f32];
                if !self.covers.is_empty() {
                    // A single album wraps the label; compilations use radial cover panels.
                    let slice = sector * self.covers.len() as f32;
                    let cover = &self.covers[(slice as usize).min(self.covers.len() - 1)];
                    let u = ((x + 1.) * 0.5 * 191.).clamp(0., 191.) as u32;
                    let v = ((y + 1.) * 0.5 * 191.).clamp(0., 191.) as u32;
                    let photo = cover.get_pixel(u, v).0;
                    let border =
                        self.covers.len() > 1 && (slice.fract() < 0.009 || slice.fract() > 0.991);
                    let mix = if border { 0. } else { 0.83 };
                    for i in 0..3 {
                        rgb[i] = rgb[i] * (1. - mix) + photo[i] as f32 * mix;
                    }
                }
                // Inked title and credits zones, and an uncovered metallic hub/rim.
                let band = if (-0.72..=-0.28).contains(&y) || (0.30..=0.70).contains(&y) {
                    0.31
                } else {
                    0.92
                };
                let vignette = 1. - 0.23 * r.min(1.);
                for value in &mut rgb {
                    *value = (*value * band * vignette + 8.).clamp(0., 255.);
                }
                pixels.push(Color32::from_rgb(rgb[0] as u8, rgb[1] as u8, rgb[2] as u8));
            }
        }
        pixels
    }
}
impl DiscArt {
    pub fn new(ctx: &egui::Context, name: &str, paths: &[String], tracks: &[Track]) -> Self {
        let label = Label::from_tracks(name, paths, tracks);
        let size = 384;
        let texture = ctx.load_texture(
            "printed-cd-label",
            egui::ColorImage {
                size: [size, size],
                pixels: label.pixels(size),
            },
            egui::TextureOptions::LINEAR,
        );
        Self {
            texture,
            title: label.title,
            subtitle: label.subtitle,
            details: label.details,
            catalogue: label.catalogue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_art_is_deduplicated_and_invalid_art_falls_back() {
        let cover = crate::library::metadata(std::path::Path::new("../tests/fixtures/artwork.mp3"));
        assert!(!cover.art.is_empty());
        let mut other = cover.clone();
        other.path = "second".into();
        let paths = vec![cover.path.clone(), other.path.clone()];
        let label = Label::from_tracks("Collection", &paths, &[cover.clone(), other.clone()]);
        assert_eq!(label.covers.len(), 1);
        other.art = vec![1, 2, 3];
        let mixed = Label::from_tracks("Collection", &paths, &[cover.clone(), other.clone()]);
        assert_eq!(mixed.covers.len(), 1);
        let fallback = Label::from_tracks("Collection", &[other.path.clone()], &[other]);
        assert!(fallback.covers.is_empty());
        assert_eq!(fallback.pixels(64).len(), 4096);
    }

    #[test]
    fn playlist_label_uses_all_tracks_and_is_reproducible() {
        let mut tracks = vec![
            Track {
                path: "a".into(),
                artist: "Artist".into(),
                title: "One".into(),
                genre: "House".into(),
                duration: 60.,
                ..Default::default()
            },
            Track {
                path: "b".into(),
                artist: "Other".into(),
                title: "Two".into(),
                duration: 90.,
                ..Default::default()
            },
        ];
        let paths = vec!["a".into(), "b".into()];
        let first = Label::from_tracks("Mix", &paths, &tracks);
        assert_eq!(first.details, "02 TRK  /  2:30  /  AUDIO");
        assert!(first.subtitle.contains("2 ARTISTS"));
        assert_eq!(
            first.pixels(64),
            Label::from_tracks("Mix", &paths, &tracks).pixels(64)
        );
        tracks[1].title = "Changed".into();
        assert_ne!(first.seed, Label::from_tracks("Mix", &paths, &tracks).seed);
        let missing = Label::from_tracks("Untitled", &["missing.wav".into()], &[]);
        assert_eq!(missing.pixels(32).len(), 1024);
    }
}
