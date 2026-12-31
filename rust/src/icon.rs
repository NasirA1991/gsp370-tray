use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use ksni::Icon;
use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayState {
    Unknown,
    Connected,
    Off,
    NoDongle,
    Permission,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconStyle {
    /// Compact battery percentage (the original look).
    Digits,
    /// The headband itself shows battery progress. Large icons also show
    /// the percentage underneath, like the desktop app icon.
    Headband,
}

impl IconStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "digits" | "digit" => Some(Self::Digits),
            "headband" | "headset" | "headset-dial" | "dial" => Some(Self::Headband),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Digits => "digits",
            Self::Headband => "headband",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconColorMode {
    /// Battery-dependent accent colours (the default).
    Colour,
    /// Strict monochrome light icon for dark panels.
    Light,
    /// Strict monochrome dark icon for light panels.
    Dark,
}

impl IconColorMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "color" | "colour" => Some(Self::Colour),
            "light" | "white" => Some(Self::Light),
            "dark" | "black" => Some(Self::Dark),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Colour => "color",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Ink used by the two monochrome modes. `None` means use the regular
    /// themed palette with battery-dependent accents.
    pub(crate) fn ink(self) -> Option<[u8; 3]> {
        match self {
            Self::Colour => None,
            Self::Light => Some([255, 255, 255]),
            Self::Dark => Some([26, 26, 26]),
        }
    }
}

const SIZES: [i32; 7] = [16, 22, 24, 32, 48, 64, 128];

// Subset of Noto Sans Medium containing the digits and the percent sign.
// Keeping the font embedded avoids fontconfig, Pango and Qt, and lets us
// render a smooth, not-too-heavy face without a runtime font dependency.  The
// subset is licensed under the SIL Open Font License 1.1; see
// assets/NotoSans-OFL.txt.
const FONT_BYTES: &[u8] = include_bytes!("../assets/NotoSans-Medium-digits.ttf");
static FONT: std::sync::LazyLock<Option<FontRef<'static>>> =
    std::sync::LazyLock::new(|| FontRef::try_from_slice(FONT_BYTES).ok());

// A crisp one-pixel 5x7 face for the 16 px tray icon.  Antialiased outlines
// turn into grey mush at that size; these keep the strokes thin and white.
const DIGITS5: [[u8; 7]; 10] = [
    [
        0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
    ],
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ],
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
    ],
    [
        0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
    ],
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
    ],
    [
        0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
    ],
    [
        0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
    ],
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
    ],
    [
        0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
    ],
    [
        0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
    ],
];

// Segment bits: A B C D E F G.
const SEGMENTS: [u8; 10] = [
    0b1111110, // 0 ABCDEF
    0b0110000, // 1 BC
    0b1101101, // 2 ABGED
    0b1111001, // 3 ABGCD
    0b0110011, // 4 FGBC
    0b1011011, // 5 AFGCD
    0b1011111, // 6 AFGECD
    0b1110000, // 7 ABC
    0b1111111, // 8
    0b1111011, // 9 ABCDFG
];

struct TextMask {
    size: u32,
    alpha: Vec<f32>,
}

impl TextMask {
    fn bitmap_mask(size: u32, label: &str, gap: usize) -> Option<Self> {
        let glyphs: Vec<[u8; 7]> = label
            .bytes()
            .map(|b| DIGITS5[(b - b'0') as usize])
            .collect();
        let units = glyphs.len() * 5 + gap * glyphs.len().saturating_sub(1);
        if units > size as usize {
            return None;
        }
        let left = (size as usize - units) / 2;
        let top = (size as usize - 7) / 2;
        let mut alpha = vec![0.0f32; (size * size) as usize];
        for (index, glyph) in glyphs.iter().enumerate() {
            for (gy, row) in glyph.iter().enumerate() {
                for gx in 0..5 {
                    if (row & (1 << (4 - gx))) != 0 {
                        let px = left + index * (5 + gap) + gx;
                        let py = top + gy;
                        if px < size as usize && py < size as usize {
                            alpha[py * size as usize + px] = 1.0;
                        }
                    }
                }
            }
        }
        Some(Self { size, alpha })
    }

    fn new(size: u32, label: &str) -> Option<Self> {
        if label.is_empty() || !label.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }

        if size <= 18 {
            let five_units = label.len() * 5 + label.len().saturating_sub(1);
            let gap = usize::from(five_units <= size as usize);
            return Self::bitmap_mask(size, label, gap);
        }

        if size <= 24 {
            // One-pixel seven-segment digits for 22-24 px.  These are larger
            // than the 5x7 face but still thin, and they stay sharp because
            // they are copied pixel-for-pixel below.
            let glyphs: Vec<u8> = label
                .bytes()
                .map(|b| SEGMENTS[(b - b'0') as usize])
                .collect();
            let units = glyphs.len() * 7 + glyphs.len().saturating_sub(1);
            if units > size as usize {
                // Three digits do not fit the seven-segment face at 22 px.
                // Fall back to the 5x7 face, using a zero gap at 16 px when
                // necessary so 100 % still shows a number.
                let five_units = label.len() * 5 + label.len().saturating_sub(1);
                let gap = usize::from(five_units <= size as usize);
                return Self::bitmap_mask(size, label, gap);
            }
            let left = (size as usize - units) / 2;
            let top = (size as usize - 10) / 2;
            let mut alpha = vec![0.0f32; (size * size) as usize];
            for (index, pattern) in glyphs.iter().enumerate() {
                let dx = left + index * 8;
                let mut put = |x: usize, y: usize| {
                    let px = dx + x;
                    let py = top + y;
                    if px < size as usize && py < size as usize {
                        alpha[py * size as usize + px] = 1.0;
                    }
                };
                if pattern & 0b1000000 != 0 {
                    for x in 1..=5 {
                        put(x, 0);
                    }
                } // A
                if pattern & 0b0100000 != 0 {
                    for y in 1..=4 {
                        put(6, y);
                    }
                } // B
                if pattern & 0b0010000 != 0 {
                    for y in 5..=8 {
                        put(6, y);
                    }
                } // C
                if pattern & 0b0001000 != 0 {
                    for x in 1..=5 {
                        put(x, 9);
                    }
                } // D
                if pattern & 0b0000100 != 0 {
                    for y in 5..=8 {
                        put(0, y);
                    }
                } // E
                if pattern & 0b0000010 != 0 {
                    for y in 1..=4 {
                        put(0, y);
                    }
                } // F
                if pattern & 0b0000001 != 0 {
                    for x in 1..=5 {
                        put(x, 4);
                    }
                } // G
            }
            return Some(Self { size, alpha });
        }

        let font_size = size as f32
            * match label.len() {
                1 => 0.52,
                2 => 0.46,
                _ => 0.36,
            };
        Self::font_mask(size, label, font_size, size as f32 / 2.0)
    }

    /// Render a label with an explicit font size and vertical centre. Used by
    /// the headband style, where the percentage sits underneath the headband.
    fn font_mask(size: u32, label: &str, font_size: f32, center_y: f32) -> Option<Self> {
        let font = FONT.as_ref()?;
        // `PxScale` is the line height (ascent + descent), not the em size.
        // Noto Sans Medium's unscaled line height is 1362/1000 em, so expand
        // the requested em size before handing it to ab_glyph.
        let scale = PxScale::from(font_size * 1.362);
        let scaled = font.as_scaled(scale);
        let glyphs: Vec<_> = label.chars().map(|c| font.glyph_id(c)).collect();
        let width: f32 = glyphs.iter().map(|id| scaled.h_advance(*id)).sum();
        // The font subset is Noto Sans Medium, whose cap height is 714/1000
        // em.  Center the visible digits and percent sign on `center_y`
        // instead of centering the taller ascent/descent box.
        let baseline = center_y + font_size * 0.714 / 2.0;
        let mut alpha = vec![0.0f32; (size * size) as usize];
        let mut x = (size as f32 - width) / 2.0;

        for id in glyphs {
            let glyph = id.with_scale_and_position(scale, point(x, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if px >= 0 && py >= 0 && px < size as i32 && py < size as i32 {
                        let index = py as usize * size as usize + px as usize;
                        alpha[index] = alpha[index].max(coverage.clamp(0.0, 1.0));
                    }
                });
            }
            x += scaled.h_advance(id);
        }

        Some(Self { size, alpha })
    }

    fn at(&self, x: f64, y: f64) -> f32 {
        let limit = self.size as f64 - 1.0;
        let x = x.clamp(0.0, limit);
        let y = y.clamp(0.0, limit);
        let x0 = x.floor() as usize;
        let y0 = y.floor() as usize;
        let x1 = (x0 + 1).min(self.size as usize - 1);
        let y1 = (y0 + 1).min(self.size as usize - 1);
        let fx = (x - x0 as f64) as f32;
        let fy = (y - y0 as f64) as f32;
        let a = self.alpha[y0 * self.size as usize + x0];
        let b = self.alpha[y0 * self.size as usize + x1];
        let c = self.alpha[y1 * self.size as usize + x0];
        let d = self.alpha[y1 * self.size as usize + x1];
        let top = a * (1.0 - fx) + b * fx;
        let bottom = c * (1.0 - fx) + d * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

fn accent(state: TrayState, battery: Option<u8>) -> [u8; 3] {
    if state != TrayState::Connected {
        return match state {
            TrayState::Permission | TrayState::Error => [255, 180, 84],
            TrayState::Off => [154, 162, 173],
            _ => [119, 128, 139],
        };
    }
    match battery {
        Some(0..=10) => [255, 92, 92],
        Some(11..=20) => [255, 180, 84],
        Some(21..=40) => [250, 186, 0],
        Some(_) => [94, 224, 138],
        None => [119, 128, 139],
    }
}

/// Signed distance to a rounded rectangle centred at the origin.
fn rounded_rect_sdf(x: f64, y: f64, half_w: f64, half_h: f64, radius: f64) -> f64 {
    let qx = x.abs() - (half_w - radius);
    let qy = y.abs() - (half_h - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

const HEADBAND_TEXT_MIN_SIZE: f64 = 48.0;

/// Work in a 24-unit square, leaving space below the cups for large labels.
/// Battery progress runs from the left ear to the right along the arch.
fn headband(x: f64, y: f64, size: f64, text: Option<&TextMask>, paint: &IconPaint) -> [f32; 4] {
    let connected = paint.state == TrayState::Connected;
    let ink = paint.headband_ink;
    let scale = if text.is_some() { size * 0.74 } else { size };
    let dx = (x - size * 0.5) * 24.0 / scale;
    let dy = y * 24.0 / scale - 12.0;
    let rgba = |c: [u8; 3], a| [c[0] as f32, c[1] as f32, c[2] as f32, a];
    let cup = rounded_rect_sdf(dx.abs() - 7.75, dy - 4.75, 3.25, 4.75, 2.5) <= 0.0;
    if cup {
        return rgba(ink, if connected { 1.0 } else { 0.55 });
    }

    let radius = 9.5;
    let half = 1.4;
    let on_band = if dy <= 0.0 {
        (dx.hypot(dy) - radius).abs() <= half
    } else {
        dy <= 2.0 && (dx.abs() - radius).abs() <= half
    };
    if on_band {
        if !connected {
            return rgba(ink, 0.45);
        }
        let filled = paint.headband_level > 0
            && (dy.min(0.0).abs().atan2(-dx) <= paint.headband_angle
                || (dx + paint.headband_cap_x).hypot(dy + paint.headband_cap_y) <= half);
        if filled {
            return rgba(paint.headband_fill, 1.0);
        }
        return rgba(ink, 0.32);
    }
    draw_text(x, y, size, text, ink)
}

fn config_home() -> Option<PathBuf> {
    if let Ok(value) = env::var("XDG_CONFIG_HOME") {
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }
    env::var("HOME")
        .ok()
        .map(|home| PathBuf::from(home).join(".config"))
}

fn kde_window_background() -> Option<[u8; 3]> {
    let path = config_home()?.join("kdeglobals");
    let text = fs::read_to_string(path).ok()?;
    let mut in_window = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_window = line.eq_ignore_ascii_case("[Colors:Window]");
            continue;
        }
        if !in_window {
            continue;
        }
        if let Some(value) = line.strip_prefix("BackgroundNormal=") {
            let channels: Vec<u8> = value
                .split(',')
                .filter_map(|part| part.trim().parse::<u8>().ok())
                .collect();
            if channels.len() >= 3 {
                return Some([channels[0], channels[1], channels[2]]);
            }
        }
    }
    None
}

/// Query the desktop color scheme through the Freedesktop portal.
///
/// `org.freedesktop.appearance.color-scheme` is the cross-desktop setting:
/// 1 means dark, 2 means light, and 0 means no preference.  The portal is the
/// primary source because it also works on GNOME and other non-KDE desktops.
fn portal_color_scheme() -> Option<bool> {
    zruntime::block_on(async {
        let connection = crate::SESSION_BUS.as_ref().ok()?;
        let proxy = zbus::Proxy::new(
            connection,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .await
        .ok()?;
        let value: zbus::wire::OwnedVariant = proxy
            .call("ReadOne", &("org.freedesktop.appearance", "color-scheme"))
            .await
            .ok()?;
        match u32::try_from(value).ok()? {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    })
}

/// Pick black-ish or white-ish foreground text for the current panel theme.
///
/// The tray's pixmap is not recoloured by the compositor, so query the
/// Freedesktop portal first, then fall back to KDE's window background colour
/// and GTK_THEME.  An environment override is available for tests and unusual
/// themes.
pub fn theme_text_color() -> [u8; 3] {
    if let Ok(value) = env::var("GSP370_TEXT_COLOR") {
        let channels: Vec<u8> = value
            .split(',')
            .filter_map(|part| part.trim().parse::<u8>().ok())
            .collect();
        if channels.len() >= 3 {
            return [channels[0], channels[1], channels[2]];
        }
    }

    if let Some(dark) = portal_color_scheme() {
        return if dark { [245, 247, 250] } else { [28, 30, 34] };
    }

    if let Some([r, g, b]) = kde_window_background() {
        let luminance = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
        return if luminance >= 140.0 {
            [28, 30, 34]
        } else {
            [245, 247, 250]
        };
    }

    if let Ok(theme) = env::var("GTK_THEME") {
        if theme.to_ascii_lowercase().contains("dark") {
            return [245, 247, 250];
        }
    }
    [245, 247, 250]
}

struct IconPaint {
    state: TrayState,
    battery: Option<u8>,
    text_color: [u8; 3],
    style: IconStyle,
    color_mode: IconColorMode,
    headband_ink: [u8; 3],
    headband_fill: [u8; 3],
    headband_level: u8,
    headband_angle: f64,
    headband_cap_x: f64,
    headband_cap_y: f64,
}

impl IconPaint {
    fn new(
        state: TrayState,
        battery: Option<u8>,
        text_color: [u8; 3],
        style: IconStyle,
        color_mode: IconColorMode,
    ) -> Self {
        let mono = color_mode.ink();
        let connected = state == TrayState::Connected;
        let headband_ink = mono.unwrap_or_else(|| {
            if connected {
                text_color
            } else {
                accent(state, None)
            }
        });
        let headband_level = battery.unwrap_or(0).min(100);
        let headband_angle = std::f64::consts::PI * f64::from(headband_level) / 100.0;
        let radius = 9.5;
        let headband_cap_x = radius * headband_angle.cos();
        let headband_cap_y = radius * headband_angle.sin();
        let headband_fill = mono.unwrap_or_else(|| {
            if text_color[0] < 140 {
                match headband_level {
                    0..=10 => [200, 36, 52],
                    11..=20 => [189, 84, 0],
                    21..=40 => [150, 104, 0],
                    _ => [18, 131, 72],
                }
            } else {
                accent(state, battery)
            }
        });
        Self {
            state,
            battery,
            text_color,
            style,
            color_mode,
            headband_ink,
            headband_fill,
            headband_level,
            headband_angle,
            headband_cap_x,
            headband_cap_y,
        }
    }
}

fn sample(x: f64, y: f64, size: f64, text: Option<&TextMask>, paint: &IconPaint) -> [f32; 4] {
    let IconPaint {
        state,
        battery,
        text_color,
        style,
        color_mode,
        ..
    } = *paint;
    let center = size / 2.0;
    let compact = size <= 24.0;
    let has_text = text.is_some();
    if style == IconStyle::Headband {
        return headband(x, y, size, text, paint);
    }
    let mono_ink = color_mode.ink();
    if compact && has_text {
        return draw_text(x, y, size, text, mono_ink.unwrap_or(text_color));
    }
    let (ring_cx, ring_cy, ring_radius, ring_half) = if compact {
        (center, center, size * 0.40, size * 0.065)
    } else {
        (center, size * 0.385, size * 0.385, size * 0.0425)
    };
    let dx = x - ring_cx;
    let dy = y - ring_cy;
    let radius = (dx * dx + dy * dy).sqrt();

    let track = [72, 78, 87];
    if (radius - ring_radius).abs() <= ring_half {
        let (color, alpha) = if let Some(ink) = mono_ink {
            if state == TrayState::Connected {
                if battery.is_some_and(|level| within_progress(dx, dy, level)) {
                    (ink, 1.0)
                } else {
                    (ink, 0.32)
                }
            } else {
                (ink, 0.42)
            }
        } else if state == TrayState::Connected {
            if let Some(level) = battery {
                if within_progress(dx, dy, level) {
                    (accent(state, battery), 1.0)
                } else {
                    (track, 1.0)
                }
            } else {
                (track, 1.0)
            }
        } else {
            (accent(state, battery), 1.0)
        };
        return [color[0] as f32, color[1] as f32, color[2] as f32, alpha];
    }

    draw_text(x, y, size, text, mono_ink.unwrap_or(text_color))
}

fn within_progress(dx: f64, dy: f64, level: u8) -> bool {
    let mut angle = dy.atan2(dx);
    angle = (angle + std::f64::consts::FRAC_PI_2).rem_euclid(std::f64::consts::TAU);
    angle / std::f64::consts::TAU <= level.min(100) as f64 / 100.0
}

fn draw_text(x: f64, y: f64, size: f64, text: Option<&TextMask>, text_color: [u8; 3]) -> [f32; 4] {
    if let Some(mask) = text {
        let coverage = mask.at(x, y);
        if coverage > 0.0 {
            // A light gamma lift keeps medium-weight strokes from washing out
            // when the icon is composited over the panel, without adding a
            // background plate.
            let coverage = if size > 18.0 && coverage >= 0.20 {
                1.0
            } else {
                coverage.powf(0.65)
            };
            return [
                text_color[0] as f32,
                text_color[1] as f32,
                text_color[2] as f32,
                coverage.min(1.0),
            ];
        }
    }

    [0.0, 0.0, 0.0, 0.0]
}

fn render(
    size: i32,
    state: TrayState,
    battery: Option<u8>,
    text_color: [u8; 3],
    style: IconStyle,
    color_mode: IconColorMode,
) -> Vec<u8> {
    let paint = IconPaint::new(state, battery, text_color, style, color_mode);
    let label = if state == TrayState::Connected {
        battery.map(|b| b.min(100).to_string()).unwrap_or_default()
    } else {
        String::new()
    };
    let text = match style {
        IconStyle::Digits => TextMask::new(size as u32, &label),
        IconStyle::Headband if size as f64 >= HEADBAND_TEXT_MIN_SIZE && !label.is_empty() => {
            let label = format!("{label}%");
            TextMask::font_mask(
                size as u32,
                &label,
                size as f32 * 0.160,
                size as f32 * 0.852,
            )
        }
        IconStyle::Headband => None,
    };
    let mut data = Vec::with_capacity((size * size * 4) as usize);

    // The 16 px bitmap face is deliberately pixel-aligned.  Supersampling a
    // one-pixel stroke would average it into grey, so copy those pixels
    // directly instead.
    if style == IconStyle::Digits && size <= 24 {
        if let Some(mask) = text.as_ref() {
            let ink = color_mode.ink().unwrap_or(text_color);
            for py in 0..size {
                for px in 0..size {
                    let coverage = mask.at(px as f64, py as f64);
                    if coverage > 0.5 {
                        data.extend_from_slice(&[255, ink[0], ink[1], ink[2]]);
                    } else {
                        data.extend_from_slice(&[0, 0, 0, 0]);
                    }
                }
            }
            return data;
        }
    }

    for py in 0..size {
        for px in 0..size {
            let mut alpha_sum = 0.0f32;
            let mut rgb_sum = [0.0f32; 3];
            for oy in 0..3 {
                for ox in 0..3 {
                    let x = px as f64 + (ox as f64 + 0.5) / 3.0;
                    let y = py as f64 + (oy as f64 + 0.5) / 3.0;
                    let sample = sample(x, y, size as f64, text.as_ref(), &paint);
                    let alpha = sample[3];
                    alpha_sum += alpha;
                    rgb_sum[0] += sample[0] * alpha;
                    rgb_sum[1] += sample[1] * alpha;
                    rgb_sum[2] += sample[2] * alpha;
                }
            }

            if alpha_sum <= 0.0 {
                data.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let alpha = (alpha_sum / 9.0).clamp(0.0, 1.0);
                let r = (rgb_sum[0] / alpha_sum).clamp(0.0, 255.0) as u8;
                let g = (rgb_sum[1] / alpha_sum).clamp(0.0, 255.0) as u8;
                let b = (rgb_sum[2] / alpha_sum).clamp(0.0, 255.0) as u8;
                data.extend_from_slice(&[(alpha * 255.0) as u8, r, g, b]);
            }
        }
    }
    data
}

pub fn icons(
    state: TrayState,
    battery: Option<u8>,
    text_color: [u8; 3],
    style: IconStyle,
    color_mode: IconColorMode,
) -> Vec<Icon> {
    SIZES
        .iter()
        .map(|&size| Icon {
            width: size,
            height: size,
            data: render(size, state, battery, text_color, style, color_mode),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_sizes_and_argb() {
        let list = icons(
            TrayState::Connected,
            Some(87),
            [255, 255, 255],
            IconStyle::Digits,
            IconColorMode::Colour,
        );
        assert_eq!(list.len(), SIZES.len());
        for icon in list {
            assert_eq!(icon.data.len(), (icon.width * icon.height * 4) as usize);
        }
    }

    #[test]
    fn icons_have_transparent_corners() {
        for style in [IconStyle::Digits, IconStyle::Headband] {
            for icon in icons(
                TrayState::Connected,
                Some(87),
                [255, 255, 255],
                style,
                IconColorMode::Colour,
            ) {
                assert_eq!(&icon.data[..4], &[0, 0, 0, 0], "{style:?}");
            }
        }
    }

    #[test]
    fn three_digit_labels_fit_compact_icons() {
        for size in [16, 22, 24] {
            assert!(
                TextMask::new(size, "100").is_some(),
                "100% should render at {size}px"
            );
        }
    }

    fn centre_alpha(icon: &Icon, x: i32, y: i32) -> u8 {
        let index = ((y * icon.width + x) * 4) as usize;
        icon.data[index]
    }

    #[test]
    fn parses_icon_styles() {
        assert_eq!(IconStyle::parse("digits"), Some(IconStyle::Digits));
        assert_eq!(IconStyle::parse("headband"), Some(IconStyle::Headband));
        assert_eq!(IconStyle::parse(" Headset "), Some(IconStyle::Headband));
        assert_eq!(IconStyle::parse("headset-dial"), Some(IconStyle::Headband));
        assert_eq!(IconStyle::parse("unknown"), None);
        assert_eq!(IconStyle::Digits.as_str(), "digits");
        assert_eq!(IconStyle::Headband.as_str(), "headband");
    }

    #[test]
    fn parses_icon_color_modes() {
        assert_eq!(IconColorMode::parse("color"), Some(IconColorMode::Colour));
        assert_eq!(
            IconColorMode::parse(" Colour "),
            Some(IconColorMode::Colour)
        );
        assert_eq!(IconColorMode::parse("light"), Some(IconColorMode::Light));
        assert_eq!(IconColorMode::parse("white"), Some(IconColorMode::Light));
        assert_eq!(IconColorMode::parse("dark"), Some(IconColorMode::Dark));
        assert_eq!(IconColorMode::parse("black"), Some(IconColorMode::Dark));
        assert_eq!(IconColorMode::parse("unknown"), None);
        assert_eq!(IconColorMode::Colour.as_str(), "color");
        assert_eq!(IconColorMode::Light.as_str(), "light");
        assert_eq!(IconColorMode::Dark.as_str(), "dark");
    }

    #[test]
    fn monochrome_icons_are_strictly_achromatic() {
        for style in [IconStyle::Digits, IconStyle::Headband] {
            for mode in [IconColorMode::Light, IconColorMode::Dark] {
                for size in SIZES {
                    for state in [
                        TrayState::Connected,
                        TrayState::Off,
                        TrayState::NoDongle,
                        TrayState::Permission,
                        TrayState::Error,
                    ] {
                        for battery in [None, Some(0), Some(25), Some(87), Some(100)] {
                            let data = render(size, state, battery, [245, 247, 250], style, mode);
                            for pixel in data.as_chunks::<4>().0 {
                                let (r, g, b) = (pixel[1], pixel[2], pixel[3]);
                                assert!(
                                    r.max(g).max(b) - r.min(g).min(b) <= 1,
                                    "{style:?} {mode:?} {size}px {state:?} {battery:?}: {pixel:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn monochrome_ignores_the_themed_palette_and_status_colors() {
        let light = render(
            64,
            TrayState::Connected,
            Some(25),
            [28, 30, 34],
            IconStyle::Headband,
            IconColorMode::Light,
        );
        let dark = render(
            64,
            TrayState::Connected,
            Some(25),
            [245, 247, 250],
            IconStyle::Headband,
            IconColorMode::Dark,
        );
        let has_opaque_color = |data: &[u8], color: [u8; 3]| {
            data.as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] == 255 && px[1..] == color)
        };
        assert!(has_opaque_color(&light, [255, 255, 255]));
        assert!(!has_opaque_color(&light, [250, 186, 0]));
        assert!(has_opaque_color(&dark, [26, 26, 26]));
        assert!(!has_opaque_color(&dark, [250, 186, 0]));
        // Compact digit-only icons must use the mono ink as well.
        for mode in [IconColorMode::Light, IconColorMode::Dark] {
            let ink = mode.ink().unwrap();
            let data = render(
                22,
                TrayState::Connected,
                Some(87),
                [250, 186, 0],
                IconStyle::Digits,
                mode,
            );
            assert!(has_opaque_color(&data, ink));
            assert!(!has_opaque_color(&data, [250, 186, 0]));
        }
    }

    #[test]
    fn headband_fills_compact_sizes() {
        let list = icons(
            TrayState::Connected,
            Some(87),
            [255, 255, 255],
            IconStyle::Headband,
            IconColorMode::Colour,
        );
        for icon in list.iter().filter(|icon| icon.width <= 24) {
            assert_eq!(centre_alpha(icon, icon.width / 2, icon.height - 2), 0);
            let mid = icon.width / 2;
            let mut opaque = 0;
            for y in 0..icon.height {
                for x in 0..icon.width {
                    if centre_alpha(icon, x, y) > 0 {
                        opaque += 1;
                    }
                }
            }
            assert!(opaque > 40, "{}px headset icon is empty", icon.width);
            assert!(
                (0..icon.height / 3).any(|y| (mid - 1..=mid).any(|x| centre_alpha(icon, x, y) > 0)),
                "{}px headset icon has no arch at the top",
                icon.width
            );
        }
    }

    #[test]
    fn headband_progress_and_label() {
        for size in SIZES {
            let image = |level| {
                render(
                    size,
                    TrayState::Connected,
                    Some(level),
                    [245, 247, 250],
                    IconStyle::Headband,
                    IconColorMode::Colour,
                )
            };
            let empty = image(0);
            let half = image(50);
            let full = image(100);
            let colored = |data: &[u8], right: bool| {
                data.as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(i, px)| {
                        (i % size as usize >= size as usize / 2) == right
                            && px[0] > 128
                            && px[2] > px[1]
                            && px[2] - px[1] > 40
                    })
                    .count()
            };
            assert_eq!(colored(&empty, false), 0);
            assert!(colored(&half, false) > colored(&half, true));
            assert!(colored(&full, true) > colored(&half, true));
            if size >= 48 {
                let start = (size * size * 3) as usize;
                assert!(half[start..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|px| px[0] > 128));
                assert_ne!(half[start..], full[start..]);
            }
        }
    }

    #[test]
    fn headband_track_is_translucent_and_cups_are_solid() {
        let data = render(
            24,
            TrayState::Connected,
            Some(25),
            [245, 247, 250],
            IconStyle::Headband,
            IconColorMode::Colour,
        );
        let px = |x: usize, y: usize| &data[(24 * y + x) * 4..(24 * y + x + 1) * 4];
        assert_eq!(px(4, 17), [255, 245, 247, 250]);
        assert_eq!(px(19, 17), px(4, 17));
        assert!((75..90).contains(&px(12, 2)[0]));
        assert!(data.as_chunks::<4>().0.contains(&[255, 250, 186, 0]));
    }

    #[test]
    fn headband_percentage_keeps_the_reference_proportions() {
        let size = 128u32;
        let font_size = size as f32 * 0.160;
        let center_y = size as f32 * 0.852;
        let mask = TextMask::font_mask(size, "25%", font_size, center_y).unwrap();
        let (mut x0, mut x1, mut y0, mut y1) = (u32::MAX, 0u32, u32::MAX, 0u32);
        for y in 0..size {
            for x in 0..size {
                if mask.alpha[(y * size + x) as usize] > 0.05 {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        let width = x1 - x0 + 1;
        let height = y1 - y0 + 1;
        assert!((35..=43).contains(&width), "percent label width: {width}");
        assert!(
            (13..=17).contains(&height),
            "percent label height: {height}"
        );
        assert!(
            ((y0 + y1) as f32 / 2.0 - center_y).abs() <= 1.5,
            "percent label is not centred below the headband"
        );

        let digits = TextMask::font_mask(size, "25", font_size, center_y).unwrap();
        let mut digits_x1 = 0;
        let mut digits_x0 = u32::MAX;
        for y in 0..size {
            for x in 0..size {
                if digits.alpha[(y * size + x) as usize] > 0.05 {
                    digits_x0 = digits_x0.min(x);
                    digits_x1 = digits_x1.max(x);
                }
            }
        }
        assert!(
            width > digits_x1 - digits_x0 + 1 + 10,
            "percent sign did not add its glyph"
        );
    }
}
