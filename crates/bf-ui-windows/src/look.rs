//! The look: colours, fonts and the few shapes every screen is made of.
//! The values follow Arc's design. The controls are normal Windows controls.

use crate::motion::{self, spring};
use crate::system;
use bf_core::kind::Kind;
use bf_ipc::Person;
use windows_reactor::*;

// The name after # is the family alone. Windows 10 does not find "Inter Medium".
pub const REGULAR: &str = "ms-appx:///fonts/Inter-Regular.ttf#Inter";
pub const MEDIUM: &str = "ms-appx:///fonts/Inter-Medium.ttf#Inter";
pub const DISPLAY: &str = "ms-appx:///fonts/Geist-Medium.ttf#Geist";

pub const WIDTH: f64 = 440.0;
pub const HEIGHT: f64 = 600.0;
pub const EDGE: f64 = 24.0;
pub const INNER: f64 = WIDTH - 2.0 * EDGE;
const CONTROL: f64 = 14.0;
pub const PANEL: f64 = 20.0;

#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub background: Color,
    pub surface: Color,
    pub muted: Color,
    pub pressed: Color,
    pub text: Color,
    pub secondary: Color,
    pub quiet: Color,
    pub border: Color,
    pub strong: Color,
    pub accent: Color,
    /// Filled parts such as the progress bar.
    pub on: Color,
    pub on_text: Color,
    pub track: Color,
    /// Text on [`Look::text`] as a background.
    pub inverse: Color,
    pub danger: Color,
    /// Behind the sign of a failure, with [`Look::on_text`] on it.
    pub alarm: Color,
    /// Windows animations are off.
    pub still: bool,
}

const fn hex(value: u32) -> Color {
    Color::rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

const DARK: Look = Look {
    background: hex(0x0E0E0F),
    surface: hex(0x151516),
    muted: hex(0x1E1E1F),
    pressed: hex(0x262627),
    text: hex(0xEBEBEB),
    secondary: hex(0xB4B4B4),
    quiet: hex(0x959595),
    border: hex(0x252526),
    strong: hex(0x353536),
    accent: hex(0x59A4FF),
    on: hex(0x297CEF),
    on_text: hex(0xFFFFFF),
    track: hex(0x303030),
    inverse: hex(0x0E0E0F),
    danger: hex(0xFF8A80),
    alarm: hex(0xD92D20),
    still: false,
};

const LIGHT: Look = Look {
    background: hex(0xFCFCFC),
    surface: hex(0xFFFFFF),
    muted: hex(0xF6F6F6),
    pressed: hex(0xEEEEEE),
    text: hex(0x171717),
    secondary: hex(0x525252),
    quiet: hex(0x696969),
    border: hex(0xECECEC),
    strong: hex(0xD9D9D9),
    accent: hex(0x0064E0),
    on: hex(0x0064E0),
    on_text: hex(0xFFFFFF),
    track: hex(0xE2E2E2),
    inverse: hex(0xFCFCFC),
    danger: hex(0xB3261E),
    alarm: hex(0xD92D20),
    still: false,
};

/// How a transfer ended.
#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Good,
    Bad,
    /// Somebody here wanted it to end, so nothing is wrong.
    Stopped,
}

impl Look {
    pub fn new(dark: bool) -> Self {
        let mut look = if dark { DARK } else { LIGHT };
        if let Some(system) = system::contrast() {
            // In a contrast theme only the colours that the person chose may appear.
            let [back, text, border, on, on_text] = system.map(|[r, g, b]| Color::rgb(r, g, b));
            (look.background, look.surface, look.muted, look.track) = (back, back, back, back);
            (look.text, look.secondary, look.quiet, look.danger) = (text, text, text, text);
            (look.border, look.strong, look.accent, look.on) = (border, border, on, on);
            look.alarm = on;
            (look.pressed, look.inverse, look.on_text) = (back, back, on_text);
        }
        look.still = !system::animations();
        look
    }
}

pub fn text(value: impl AsRef<str>, size: f64, font: &str, color: Color) -> TextBlock {
    TextBlock::new()
        .text(value)
        .font_size(size)
        .font_family(font)
        .foreground(color)
        .character_spacing(if font == DISPLAY { -30 } else { -10 })
        .vertical_alignment(VerticalAlignment::Center)
}

pub fn icon(glyph: &str, size: f64, color: Color) -> FontIcon {
    FontIcon::new().glyph(glyph).font_size(size).foreground(color)
}

pub fn glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Folder => "\u{E8B7}",
        Kind::Picture => "\u{E91B}",
        Kind::Video => "\u{E714}",
        Kind::Audio => "\u{E8D6}",
        Kind::Archive => "\u{F012}",
        Kind::Program => "\u{ECAA}",
        Kind::Document | Kind::Other => "\u{E8A5}",
    }
}

fn paint(normal: Color, hover: Color, press: Color, border: Color, radius: f64) -> ResourceOverrides {
    ResourceOverrides::new()
        .set("ButtonBackground", normal)
        .set("ButtonBackgroundPointerOver", hover)
        .set("ButtonBackgroundPressed", press)
        .set("ButtonBackgroundDisabled", normal)
        .set("ButtonBorderBrush", border)
        .set("ButtonBorderBrushPointerOver", border)
        .set("ButtonBorderBrushPressed", border)
        .set("ButtonBorderBrushDisabled", border)
        .set("ControlCornerRadius", CornerRadius::uniform(radius))
}

/// A corner that bends like on an iPhone. An edge begins to bend earlier than on a circle, so the eye finds no point
/// where straight becomes round. Windows only knows circles, so small drawings lie over the corners.
/// The numbers are those of the website, see decision 0012.
struct Curve {
    /// The circle that Windows would draw
    radius: f64,
    /// How far from the corner the edge begins to bend
    reach: f64,
    power: f64,
}

const PANEL_CURVE: Curve = Curve {
    radius: PANEL,
    reach: PANEL * 1.528,
    power: 3.34,
};
const CONTROL_CURVE: Curve = Curve {
    radius: CONTROL,
    reach: CONTROL * 1.33,
    power: 2.83,
};

impl Curve {
    /// The points from the left edge to the upper one, `inset` pixels further inside
    fn points(&self, inset: f64) -> Vec<(f64, f64)> {
        const STEPS: i32 = 16;
        let reach = self.reach - inset;
        (0..=STEPS)
            .map(|step| {
                let angle = f64::from(step) / f64::from(STEPS) * std::f64::consts::FRAC_PI_2;
                let along = |part: f64| self.reach - reach * part.max(0.0).powf(2.0 / self.power);
                (along(angle.cos()), along(angle.sin()))
            })
            .collect()
    }

    /// What lies outside of the curve in the colour around it, and the thin line along the curve
    fn drawing(&self, left: bool, top: bool, behind: Color, edge: Color) -> EncodedImage {
        let at = |(x, y): (f64, f64)| {
            let flip = |value: f64, stays: bool| if stays { value } else { self.reach - value };
            format!("{:.2} {:.2}", flip(x, left), flip(y, top))
        };
        let line = |points: Vec<(f64, f64)>| -> String {
            let points: Vec<String> = points.into_iter().map(at).collect();
            points.join("L")
        };
        let fill = |color: Color, path: String| {
            let Color { a, r, g, b } = color;
            let clear = f64::from(a) / 255.0;
            format!("<path fill='#{r:02X}{g:02X}{b:02X}' fill-opacity='{clear:.3}' d='M{path}Z'/>")
        };
        let (outer, mut inner) = (self.points(0.0), self.points(1.0));
        inner.reverse();
        let mut outside = vec![(0.0, 0.0)];
        outside.extend(&outer);
        let ring = outer.into_iter().chain(inner).collect();
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{0:.2}' height='{0:.2}' viewBox='0 0 {0:.2} {0:.2}'>{1}{2}</svg>",
            self.reach,
            fill(behind, line(outside)),
            fill(edge, line(ring)),
        );
        EncodedImage::new(svg.into_bytes())
    }

    /// Lies over something with a circle in its corners. `behind` is the colour around it, `edge` that of its line.
    fn over(&self, behind: Color, edge: Color) -> Vec<View> {
        let mut parts: Vec<View> = vec![
            Border::new()
                .border_brush(edge)
                .border_thickness(1.0)
                .corner_radius(self.under())
                .is_hit_test_visible(false)
                .into(),
        ];
        for (left, top) in [(true, true), (false, true), (true, false), (false, false)] {
            let across = if left {
                HorizontalAlignment::Left
            } else {
                HorizontalAlignment::Right
            };
            let down = if top {
                VerticalAlignment::Top
            } else {
                VerticalAlignment::Bottom
            };
            let corner = Image::new()
                .source_svg(self.drawing(left, top, behind, edge))
                .width(self.reach)
                .height(self.reach)
                .is_hit_test_visible(false)
                .horizontal_alignment(across)
                .vertical_alignment(down);
            parts.push(corner.into());
        }
        parts
    }

    /// The circle below the drawings. It is a bit smaller, so it never looks out from under them.
    fn under(&self) -> f64 {
        self.radius * 0.82
    }
}

/// A button that is off must also look like it.
pub fn usable(button: Button, on: bool) -> Button {
    button.is_enabled(on).opacity(if on { 1.0 } else { 0.4 })
}

/// Title above, detail below, cut off when too long.
pub fn lines(title: TextBlock, detail: TextBlock) -> StackPanel {
    StackPanel::new()
        .spacing(2.0)
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            title.text_trimming(TextTrimming::CharacterEllipsis),
            detail.text_trimming(TextTrimming::CharacterEllipsis),
        ))
}

/// Content that can be longer than its place. A scrolling area cuts off whatever leaves it, so this one is a bit
/// larger on every side. Highlights and focus rings stay whole, and the scrollbar stands beside the content.
pub fn scroll(content: StackPanel) -> ScrollViewer {
    const ROOM: Thickness = Thickness::new(14.0, 4.0, 14.0, 4.0);
    ScrollViewer::new()
        .margin(Thickness::new(-ROOM.left, -ROOM.top, -ROOM.right, -ROOM.bottom))
        .content(content.margin(ROOM))
}

impl Look {
    pub fn title(&self, value: impl AsRef<str>) -> TextBlock {
        text(value, 28.0, DISPLAY, self.text)
            .text_wrapping(TextWrapping::Wrap)
            .max_lines(2)
            .text_trimming(TextTrimming::CharacterEllipsis)
            .automation_heading_level(AutomationHeadingLevel::Level1)
    }

    pub fn note(&self, value: impl AsRef<str>) -> TextBlock {
        text(value, 13.0, REGULAR, self.secondary).text_wrapping(TextWrapping::Wrap)
    }

    pub fn strong(&self, value: impl AsRef<str>) -> TextBlock {
        text(value, 14.0, MEDIUM, self.text)
    }

    pub fn small(&self, value: impl AsRef<str>) -> TextBlock {
        text(value, 12.0, REGULAR, self.quiet)
    }

    /// Heading of a part of a screen.
    pub fn label(&self, value: impl AsRef<str>) -> TextBlock {
        text(value, 13.0, MEDIUM, self.secondary)
            .horizontal_alignment(HorizontalAlignment::Left)
            .automation_heading_level(AutomationHeadingLevel::Level2)
    }

    /// The one main button of a screen.
    pub fn primary(&self, label: &str, click: Callback<()>) -> Button {
        let soft = |a| Color { a, ..self.text };
        let paint = paint(
            self.text,
            soft(232),
            soft(214),
            Color::transparent(),
            CONTROL_CURVE.under(),
        );
        self.wide(label, self.inverse, paint, Color::transparent(), click)
    }

    pub fn secondary(&self, label: &str, click: Callback<()>) -> Button {
        let clear = Color::transparent();
        let paint = paint(self.surface, self.muted, self.pressed, clear, CONTROL_CURVE.under());
        self.wide(label, self.text, paint, self.border, click)
    }

    fn wide(&self, label: &str, color: Color, paint: ResourceOverrides, edge: Color, click: Callback<()>) -> Button {
        let label_text = text(label, 14.0, MEDIUM, color).horizontal_alignment(HorizontalAlignment::Center);
        self.shaped(edge, label_text)
            .height(42.0)
            .resource_overrides(paint)
            .automation_name(label)
            .on_click(click)
    }

    /// A button whose corners are drawn. Its content fills it, so that the drawings reach the corners.
    fn shaped(&self, edge: Color, content: impl Into<View>) -> Button {
        let mut parts = CONTROL_CURVE.over(self.background, edge);
        parts.push(content.into());
        Button::new()
            .padding(0.0)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .horizontal_content_alignment(HorizontalAlignment::Stretch)
            .vertical_content_alignment(VerticalAlignment::Stretch)
            // The button keeps room for a line of its own, which is drawn here.
            .content(Grid::new().margin(-1.0).children(parts))
    }

    /// A short word inside a row.
    pub fn link(&self, label: &str, name: &str, click: Callback<()>) -> Button {
        let clear = Color::transparent();
        Button::new()
            .height(32.0)
            .padding(Thickness::xy(10.0, 0.0))
            .resource_overrides(paint(clear, self.muted, self.pressed, clear, 16.0))
            .automation_name(name)
            .on_click(click)
            .content(text(label, 13.0, MEDIUM, self.accent))
    }

    pub fn icon_button(&self, glyph: &str, name: &str, click: Callback<()>) -> Button {
        let clear = Color::transparent();
        Button::new()
            .width(32.0)
            .height(32.0)
            .padding(0.0)
            .resource_overrides(paint(clear, self.muted, self.pressed, clear, 16.0))
            .automation_name(name)
            .on_click(click)
            .content(icon(glyph, 14.0, self.quiet))
    }

    /// One bordered group. Thin lines separate its rows.
    pub fn group(&self, rows: Vec<View>) -> Border {
        let rows = rows.into_iter().enumerate();
        self.list(rows.map(|(index, row)| (index.to_string(), row)).collect(), false)
    }

    /// The same for rows that come and go. Each one has a name of its own, and while the list is `lively`, a new one
    /// comes in and the others make room.
    pub fn list(&self, rows: Vec<(String, View)>, lively: bool) -> Border {
        let join = if lively { motion::JOIN } else { motion::HERE };
        let parts = rows.into_iter().enumerate().map(|(index, (key, row))| {
            let line = Border::new().height(1.0).margin(Thickness::xy(16.0, 0.0));
            let line = line.background(if index == 0 { Color::transparent() } else { self.border });
            let row = StackPanel::new().children((line, row));
            keyed(key, motion::play(join, self.still, row))
        });
        let rows = StackPanel::new()
            .margin(Thickness::new(4.0, 3.0, 4.0, 4.0))
            .keyed_children(parts);
        let rows = if lively {
            rows.children_transitions(motion::ROWS)
        } else {
            rows
        };
        self.panel(ScrollViewer::new().content(rows).margin(1.0))
            .vertical_alignment(VerticalAlignment::Top)
    }

    /// The bordered surface around a group
    pub fn panel(&self, content: impl Into<View>) -> Border {
        let mut parts: Vec<View> = vec![content.into()];
        parts.extend(PANEL_CURVE.over(self.background, self.border));
        Border::new()
            .background(self.surface)
            .corner_radius(PANEL_CURVE.under())
            .content(Grid::new().children(parts))
    }

    /// Icon, two lines of text, and something at the end.
    pub fn row(&self, start: impl Into<View>, middle: StackPanel, end: impl Into<View>) -> Grid {
        Grid::new()
            .height(56.0)
            .margin(Thickness::new(12.0, 0.0, 8.0, 0.0))
            .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .column_spacing(12.0)
            .children((
                // Some icons are narrower, but the words after them stay in line.
                Border::new()
                    .min_width(20.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(start),
                middle.grid_column(1),
                Border::new()
                    .grid_column(2)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(end),
            ))
    }

    /// A row that can be pressed as a whole. Its corners follow the group around it.
    pub fn row_button(&self, name: &str, content: impl Into<View>, click: Callback<()>) -> Button {
        let clear = Color::transparent();
        Button::new()
            .min_height(48.0)
            .padding(0.0)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .horizontal_content_alignment(HorizontalAlignment::Stretch)
            .resource_overrides(paint(clear, self.muted, self.pressed, clear, PANEL - 5.0))
            .automation_name(name)
            .on_click(click)
            .content(content)
    }

    /// A small button with its icon above the word. Several stand side by side.
    pub fn tile(&self, glyph: &str, label: &str, click: Callback<()>) -> Button {
        let content = StackPanel::new()
            .spacing(8.0)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                icon(glyph, 18.0, self.secondary).horizontal_alignment(HorizontalAlignment::Center),
                text(label, 13.0, MEDIUM, self.text).horizontal_alignment(HorizontalAlignment::Center),
            ));
        let clear = Color::transparent();
        let paint = paint(self.surface, self.muted, self.pressed, clear, CONTROL_CURVE.under());
        self.shaped(self.border, content)
            .height(64.0)
            .resource_overrides(paint)
            .automation_name(label)
            .on_click(click)
    }

    /// Always dark on white, because not every phone reads the opposite.
    pub fn qr(&self, address: &str, size: f64) -> Border {
        const EMPTY: i32 = 4;
        let plate = Border::new()
            .corner_radius(PANEL)
            .background(hex(0xFFFFFF))
            .border_brush(self.border)
            .border_thickness(1.0)
            .horizontal_alignment(HorizontalAlignment::Center);
        let Ok(code) = qrcodegen::QrCode::encode_text(address, qrcodegen::QrCodeEcc::Medium) else {
            return plate;
        };
        let (count, mut path) = (code.size(), String::new());
        for y in 0..count {
            for x in (0..count).filter(|x| code.get_module(*x, y)) {
                path += &format!("M{} {}h1v1h-1z", x + EMPTY, y + EMPTY);
            }
        }
        let all = count + 2 * EMPTY;
        // Whole pixels per square keep the edges sharp.
        let size = f64::from(all) * (size / f64::from(all)).floor().max(1.0);
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 {all} {all}' \
             shape-rendering='crispEdges'><path fill='#000' d='{path}'/></svg>"
        );
        let image = Image::new().source_svg(EncodedImage::new(svg.into_bytes()));
        plate.content(image.width(size).height(size).automation_name("QR code"))
    }

    /// A row that leads to another screen.
    pub fn next(&self, glyph: &str, title: &str, detail: &str, click: Callback<()>) -> Button {
        self.next_with(icon(glyph, 18.0, self.secondary), title, detail, click)
    }

    pub fn next_with(&self, sign: impl Into<View>, title: &str, detail: &str, click: Callback<()>) -> Button {
        let row = self.row(
            sign,
            lines(self.strong(title), self.small(detail)),
            icon("\u{E76C}", 11.0, self.quiet).margin(Thickness::xy(8.0, 0.0)),
        );
        self.row_button(&format!("{title}, {detail}"), row, click)
    }

    /// Lies invisibly over a drawn control and gives it what Windows expects of one that is on or off:
    /// keyboard, focus, and the state for screen readers.
    fn state(&self, name: &str, on: bool, click: impl Fn() + 'static) -> ToggleButton {
        ToggleButton::new()
            .automation_name(name)
            .is_checked(on)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Stretch)
            .opacity(0.0)
            .on_is_checked_changed(move |now: Option<bool>| {
                // Also called when the app itself changes the state.
                if now != Some(on) {
                    click();
                }
            })
    }

    /// The switcher: a raised plate springs to the chosen option. Arrow keys work too.
    pub fn switcher(&self, options: &[&str], chosen: usize, choose: Callback<usize>) -> Border {
        const PAD: f64 = 4.0;
        let count = options.len();
        let width = (INNER - 2.0 * PAD - 2.0) / count as f64;
        let plate = Border::new()
            .width(width)
            .horizontal_alignment(HorizontalAlignment::Left)
            .background(self.surface)
            .border_brush(self.strong)
            .border_thickness(1.0)
            .corner_radius(CONTROL - PAD)
            .is_hit_test_visible(false);
        let plate = spring(width * chosen as f64, 0.0, self.still, plate);
        let labels = options.iter().enumerate().map(|(index, label)| -> View {
            let choose = choose.clone();
            let on = index == chosen;
            Grid::new()
                .grid_column(index as i32)
                .children((
                    text(label, 13.0, MEDIUM, if on { self.accent } else { self.quiet })
                        .horizontal_alignment(HorizontalAlignment::Center),
                    self.state(label, on, move || choose.call(index)),
                ))
                .into()
        });
        let columns = vec![GridLength::STAR; count];
        let keys = choose.clone();
        Border::new()
            .height(42.0)
            .background(self.muted)
            .border_brush(self.border)
            .border_thickness(1.0)
            .corner_radius(CONTROL)
            .padding(PAD)
            .on_preview_key_down(RoutedCallback::new(move |event: KeyEventInfo| {
                let next = match event.key {
                    VirtualKey::LEFT => chosen.checked_sub(1),
                    VirtualKey::RIGHT => Some(chosen + 1).filter(|next| *next < count),
                    _ => return false,
                };
                if let Some(next) = next {
                    keys.call(next);
                }
                true
            }))
            .content(Grid::new().children(vec![
                plate,
                Grid::new()
                    .columns(columns)
                    .children(labels.collect::<Vec<View>>())
                    .into(),
            ]))
    }

    fn knob(&self, on: bool) -> Border {
        let thumb = Border::new()
            .width(18.0)
            .height(18.0)
            .corner_radius(9.0)
            .background(hex(0xFFFFFF))
            .horizontal_alignment(HorizontalAlignment::Left);
        let thumb = spring(if on { 18.0 } else { 0.0 }, 0.0, self.still, thumb);
        Border::new()
            .width(42.0)
            .height(24.0)
            .corner_radius(12.0)
            .padding(3.0)
            .background(if on { self.on } else { self.track })
            .content(thumb)
    }

    /// On or off, in the same style as the switcher.
    pub fn toggle(&self, label: &str, detail: &str, on: bool, click: Callback<()>) -> Grid {
        let words = if detail.is_empty() {
            StackPanel::new()
                .vertical_alignment(VerticalAlignment::Center)
                .children((self.strong(label),))
        } else {
            lines(self.strong(label), self.small(detail).text_wrapping(TextWrapping::Wrap))
                .margin(Thickness::xy(0.0, 9.0))
        };
        let content = Grid::new()
            .min_height(if detail.is_empty() { 48.0 } else { 56.0 })
            .margin(Thickness::xy(12.0, 0.0))
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(12.0)
            .children((words, self.knob(on).grid_column(1)));
        Grid::new().children((content, self.state(label, on, move || click.call(()))))
    }

    /// A file that can be left out.
    pub fn check(&self, name: &str, on: bool, content: impl Into<View>, click: Callback<()>) -> Grid {
        let mark = Border::new()
            .width(20.0)
            .height(20.0)
            .corner_radius(6.0)
            .border_thickness(if on { 0.0 } else { 1.5 })
            .border_brush(self.strong)
            .background(if on { self.on } else { Color::transparent() })
            .margin(Thickness::new(12.0, 0.0, 0.0, 0.0))
            .vertical_alignment(VerticalAlignment::Center)
            .content(icon(
                "\u{E73E}",
                12.0,
                if on { self.on_text } else { Color::transparent() },
            ));
        Grid::new().columns([GridLength::Auto, GridLength::STAR]).children((
            mark,
            Border::new().grid_column(1).content(content),
            self.state(name, on, move || click.call(())).grid_column_span(2),
        ))
    }

    pub fn bar(&self, share: f64, width: f64) -> Border {
        // The whole bar lies there and is pushed in from the left, so it flows instead of jumping with every number.
        let missing = width - (width * share.clamp(0.0, 1.0)).max(6.0);
        let filled = Border::new().width(width).corner_radius(3.0).background(self.on);
        let filled = motion::flow(missing, self.still, filled);
        Border::new()
            .height(6.0)
            .width(width)
            .corner_radius(3.0)
            .border_thickness(if self.track == self.background { 1.0 } else { 0.0 })
            .border_brush(self.border)
            .background(self.track)
            .content(filled)
    }

    pub fn avatar(&self, person: &Person, size: f64) -> Border {
        let picture = person.picture.as_deref();
        self.face(
            &person.name,
            picture.and_then(|path| Image::new().source_file(path).ok()),
            size,
        )
    }

    pub fn face(&self, name: &str, image: Option<Image>, size: f64) -> Border {
        let first = name.trim().chars().next().map(|first| first.to_uppercase().to_string());
        let content: View = match image {
            Some(image) => image.width(size).height(size).stretch(Stretch::UniformToFill).into(),
            None => text(first.unwrap_or_default(), size * 0.4, MEDIUM, self.text)
                .horizontal_alignment(HorizontalAlignment::Center)
                .into(),
        };
        Border::new()
            .width(size)
            .height(size)
            .corner_radius(size / 2.0)
            .background(self.pressed)
            .border_brush(self.border)
            .border_thickness(1.0)
            .vertical_alignment(VerticalAlignment::Center)
            .content(content)
    }

    pub fn field(&self, value: &str, hint: &str, name: &str, change: Callback<std::rc::Rc<str>>) -> TextBox {
        TextBox::new()
            .text(value)
            .placeholder_text(hint)
            .automation_name(name)
            .height(42.0)
            .corner_radius(CONTROL)
            .padding(Thickness::new(14.0, 11.0, 14.0, 0.0))
            .background(self.surface)
            .border_brush(self.strong)
            .border_thickness(1.0)
            .on_text_changed(change)
    }

    /// Something has failed: large at the end of a transfer, small in lists. It is drawn here, because the signs of the
    /// font do not sit in the middle.
    pub fn alarm(&self, large: bool) -> Border {
        let (size, width, height, gap) = if large {
            (72.0, 6.0, 23.0, 5.0)
        } else {
            (20.0, 2.0, 7.0, 1.0)
        };
        let part = |height: f64| {
            Border::new()
                .width(width)
                .height(height)
                .corner_radius(width / 2.0)
                .background(self.on_text)
        };
        let sign = StackPanel::new()
            .spacing(gap)
            .vertical_alignment(VerticalAlignment::Center)
            .horizontal_alignment(HorizontalAlignment::Center)
            .children((part(height), part(width)));
        Border::new()
            .width(size)
            .height(size)
            .corner_radius(size / 2.0)
            .background(self.alarm)
            .content(sign)
    }

    /// A round mark for the end of a transfer.
    pub fn mark(&self, end: End, above: f64) -> View {
        let round = |color| {
            Border::new()
                .width(72.0)
                .height(72.0)
                .corner_radius(36.0)
                .background(color)
        };
        let (mark, phases) = match end {
            End::Good => (
                round(self.on).content(icon("\u{E73E}", 30.0, self.on_text)),
                motion::LAND,
            ),
            End::Bad => (self.alarm(true), motion::SHAKE),
            End::Stopped => {
                let sign = Border::new()
                    .width(20.0)
                    .height(20.0)
                    .corner_radius(5.0)
                    .background(self.quiet)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center);
                (round(self.pressed).content(sign), motion::JOIN)
            }
        };
        Border::new()
            .margin(Thickness::new(0.0, above, 0.0, 6.0))
            .content(motion::play(
                phases,
                self.still,
                mark.horizontal_alignment(HorizontalAlignment::Center),
            ))
            .into()
    }

    /// Dashed frame of the drop area. Shapes have no dashes here, a small drawing has.
    pub fn dashes(&self, width: f64, height: f64, active: bool) -> Image {
        let Color { r, g, b, .. } = if active { self.accent } else { self.strong };
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}' viewBox='0 0 {width} {height}'>\
             <rect x='0.75' y='0.75' width='{}' height='{}' rx='24' fill='none' stroke='#{r:02X}{g:02X}{b:02X}' \
             stroke-width='1.5' stroke-dasharray='5 5'/></svg>",
            width - 1.5,
            height - 1.5
        );
        Image::new()
            .width(width)
            .height(height)
            .is_hit_test_visible(false)
            .source_svg(EncodedImage::new(svg.into_bytes()))
    }
}
