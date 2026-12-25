//! Small, CPU-only startup surface shared by the Android host and host-side tests.
//! Navigation uses the same rectangles for drawing and input.
use rescue_core::{Project, Store, TaskState};
use std::path::Path;

const BG: Color = [13, 20, 32, 255];
const PANEL: Color = [25, 36, 54, 255];
const BORDER: Color = [43, 60, 82, 255];
const INK: Color = [236, 243, 249, 255];
const SECONDARY: Color = [173, 192, 210, 255];
const ACCENT: Color = [73, 220, 181, 255];
const WARN: Color = [252, 185, 103, 255];
type Color = [u8; 4];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Route {
    #[default]
    Dashboard,
    Tasks,
    About,
}
impl Route {
    pub(crate) fn from_byte(n: u8) -> Self {
        match n {
            1 => Self::Tasks,
            2 => Self::About,
            _ => Self::Dashboard,
        }
    }
    pub(crate) fn to_byte(self) -> u8 {
        match self {
            Self::Dashboard => 0,
            Self::Tasks => 1,
            Self::About => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Navigate(Route),
    CreateProject,
    PreviousPage,
    NextPage,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}
impl Rect {
    fn contains(self, x: usize, y: usize) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

pub(crate) struct Ui {
    pub(crate) route: Route,
    page: usize,
    project: Option<Project>,
    store: Option<Store>,
    status: &'static str,
}
impl Ui {
    pub(crate) fn new(root: Option<&Path>) -> Self {
        let mut ui = Self {
            route: Route::Dashboard,
            page: 0,
            project: None,
            store: root.map(Store::new),
            status: "STORAGE UNAVAILABLE",
        };
        ui.refresh();
        ui
    }
    pub(crate) fn refresh(&mut self) {
        if let Some(store) = &self.store {
            match store.load("local") {
                Ok(project) => {
                    self.status = "LOCAL CHECKPOINT LOADED";
                    self.project = Some(project);
                }
                Err(rescue_core::RescueError::Io(error))
                    if error.kind() == std::io::ErrorKind::NotFound =>
                {
                    self.status = "NO LOCAL PROJECT";
                    self.project = None;
                }
                Err(_) => {
                    self.status = "CHECKPOINT READ FAILED";
                    self.project = None;
                }
            }
        }
    }
    pub(crate) fn navigate(&mut self, route: Route) {
        self.route = route;
        self.page = 0;
        self.refresh();
    }
    pub(crate) fn activate(&mut self, action: Action, layout: Layout) {
        self.page = self.page.min(self.pages(layout) - 1);
        match action {
            Action::Navigate(r) => self.navigate(r),
            Action::CreateProject => {
                // Creation is concrete and explicit; save uses compare-and-swap,
                // so even an unseen or corrupt checkpoint is never overwritten.
                if let (Some(store), None) = (&self.store, &self.project) {
                    let result =
                        Project::new("local", "Local workspace").and_then(|p| store.save(&p, None));
                    match result {
                        Ok(p) => {
                            self.project = Some(p);
                            self.status = "LOCAL PROJECT CREATED";
                            self.page = 0;
                        }
                        Err(_) => self.status = "CREATE FAILED - NO OVERWRITE",
                    }
                }
            }
            Action::PreviousPage => self.page = self.page.saturating_sub(1),
            Action::NextPage => {
                if self.page + 1 < self.pages(layout) {
                    self.page += 1
                }
            }
        }
    }
    fn pages(&self, layout: Layout) -> usize {
        self.project
            .as_ref()
            .map_or(1, |p| p.tasks().len().div_ceil(layout.rows).max(1))
    }
    fn task_count(&self) -> usize {
        self.project.as_ref().map_or(0, |p| p.tasks().len())
    }
    fn completed(&self) -> usize {
        self.project.as_ref().map_or(0, |p| {
            p.tasks()
                .iter()
                .filter(|t| t.state() == TaskState::Completed)
                .count()
        })
    }
    pub(crate) fn hit(&self, layout: Layout, x: usize, y: usize) -> Option<Action> {
        for (route, rect) in layout.nav() {
            if rect.contains(x, y) {
                return Some(Action::Navigate(route));
            }
        }
        match self.route {
            Route::Dashboard
                if self.store.is_some()
                    && self.project.is_none()
                    && self.status == "NO LOCAL PROJECT" =>
            {
                layout
                    .create()
                    .contains(x, y)
                    .then_some(Action::CreateProject)
            }
            Route::Tasks => {
                let page = self.page.min(self.pages(layout) - 1);
                if page > 0 && layout.previous().contains(x, y) {
                    Some(Action::PreviousPage)
                } else if page + 1 < self.pages(layout) && layout.next().contains(x, y) {
                    Some(Action::NextPage)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    pub(crate) w: usize,
    pub(crate) h: usize,
    rows: usize,
}
impl Layout {
    pub(crate) fn for_view(w: usize, h: usize) -> Self {
        if w > h {
            Self {
                w: 640,
                h: 360,
                rows: 3,
            }
        } else {
            Self {
                w: 360,
                h: 640,
                rows: 8,
            }
        }
    }
    fn nav(self) -> [(Route, Rect); 3] {
        let width = (self.w - 32 - 16) / 3;
        [Route::Dashboard, Route::Tasks, Route::About].map_with_index(|i, route| {
            (
                route,
                Rect {
                    x: 16 + i * (width + 8),
                    y: self.h - 62,
                    w: width,
                    h: 46,
                },
            )
        })
    }
    fn create(self) -> Rect {
        Rect {
            x: 24,
            y: self.h - 122,
            w: self.w - 48,
            h: 48,
        }
    }
    fn previous(self) -> Rect {
        Rect {
            x: 24,
            y: self.h - 118,
            w: 100,
            h: 44,
        }
    }
    fn next(self) -> Rect {
        Rect {
            x: self.w - 124,
            y: self.h - 118,
            w: 100,
            h: 44,
        }
    }
}
trait MapIndexed<T, const N: usize> {
    fn map_with_index<R>(self, f: impl FnMut(usize, T) -> R) -> [R; N];
}
impl<T, const N: usize> MapIndexed<T, N> for [T; N] {
    fn map_with_index<R>(self, mut f: impl FnMut(usize, T) -> R) -> [R; N] {
        let mut iter = self.into_iter().enumerate();
        std::array::from_fn(|_| {
            let (i, t) = iter.next().expect("array length known");
            f(i, t)
        })
    }
}

/// Physical content frame, letterboxed to the matching logical layout.
/// The same conversion is used when drawing and interpreting touch.
#[derive(Clone, Copy)]
pub(crate) struct Viewport {
    pub(crate) layout: Layout,
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) w: usize,
    pub(crate) h: usize,
}
impl Viewport {
    pub(crate) fn new(x: usize, y: usize, w: usize, h: usize) -> Option<Self> {
        if w == 0 || h == 0 {
            return None;
        }
        let layout = Layout::for_view(w, h);
        let scale = (w as f64 / layout.w as f64).min(h as f64 / layout.h as f64);
        let vw = (layout.w as f64 * scale).floor() as usize;
        let vh = (layout.h as f64 * scale).floor() as usize;
        if vw == 0 || vh == 0 {
            return None;
        }
        Some(Self {
            layout,
            x: x + (w - vw) / 2,
            y: y + (h - vh) / 2,
            w: vw,
            h: vh,
        })
    }
    pub(crate) fn logical(self, x: f32, y: f32) -> Option<(usize, usize)> {
        if !x.is_finite() || !y.is_finite() || x < self.x as f32 || y < self.y as f32 {
            return None;
        }
        let xx = (x - self.x as f32) as usize;
        let yy = (y - self.y as f32) as usize;
        if xx >= self.w || yy >= self.h {
            return None;
        }
        Some((xx * self.layout.w / self.w, yy * self.layout.h / self.h))
    }
}

pub(crate) struct Canvas {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) pixels: Vec<Color>,
}
impl Canvas {
    fn new(layout: Layout) -> Self {
        Self {
            w: layout.w,
            h: layout.h,
            pixels: vec![BG; layout.w * layout.h],
        }
    }
    fn rect(&mut self, rect: Rect, color: Color) {
        let x1 = rect.x.saturating_add(rect.w).min(self.w);
        let y1 = rect.y.saturating_add(rect.h).min(self.h);
        if rect.x >= x1 || rect.y >= y1 {
            return;
        }
        for y in rect.y..y1 {
            self.pixels[y * self.w + rect.x..y * self.w + x1].fill(color);
        }
    }
    fn box_(&mut self, rect: Rect, color: Color) {
        self.rect(rect, BORDER);
        if rect.w > 2 && rect.h > 2 {
            self.rect(
                Rect {
                    x: rect.x + 1,
                    y: rect.y + 1,
                    w: rect.w - 2,
                    h: rect.h - 2,
                },
                color,
            );
        }
    }
    fn text(&mut self, x: usize, y: usize, value: &str, size: usize, color: Color, limit: usize) {
        for (index, ch) in value.chars().take(limit).enumerate() {
            let x = x + index * 6 * size;
            for (row, bits) in glyph(ch).into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.rect(
                            Rect {
                                x: x + col * size,
                                y: y + row * size,
                                w: size,
                                h: size,
                            },
                            color,
                        );
                    }
                }
            }
        }
    }
    fn button(&mut self, r: Rect, label: &str, selected: bool) {
        self.box_(r, if selected { ACCENT } else { PANEL });
        let glyph_size = if r.w >= label.len() * 12 + 12 { 2 } else { 1 };
        let textw = label.len() * 6 * glyph_size;
        self.text(
            r.x + r.w.saturating_sub(textw) / 2,
            r.y + r.h.saturating_sub(7 * glyph_size) / 2,
            label,
            glyph_size,
            if selected { BG } else { INK },
            r.w / (6 * glyph_size),
        );
    }
}
pub(crate) fn render(ui: &Ui, layout: Layout) -> Canvas {
    let mut c = Canvas::new(layout);
    let wide = layout.w > layout.h;
    let title_y = 20;
    c.rect(
        Rect {
            x: 16,
            y: title_y,
            w: 4,
            h: 32,
        },
        ACCENT,
    );
    c.text(28, title_y + 1, "AGENT RESCUE", 3, INK, 20);
    c.text(28, title_y + 26, "LOCAL CONTROL CENTER", 1, SECONDARY, 40);
    c.rect(
        Rect {
            x: 16,
            y: 66,
            w: layout.w - 32,
            h: 1,
        },
        BORDER,
    );
    let title = match ui.route {
        Route::Dashboard => "DASHBOARD",
        Route::Tasks => "TASKS",
        Route::About => "ABOUT",
    };
    c.text(24, 82, title, 2, ACCENT, 32);
    match ui.route {
        Route::Dashboard => {
            let boxy = 106;
            let boxw = (layout.w - 56) / 2;
            c.box_(
                Rect {
                    x: 24,
                    y: boxy,
                    w: boxw,
                    h: 70,
                },
                PANEL,
            );
            c.text(34, boxy + 12, "TASKS", 1, SECONDARY, 20);
            c.text(34, boxy + 31, &ui.task_count().to_string(), 3, INK, 12);
            c.box_(
                Rect {
                    x: 32 + boxw,
                    y: boxy,
                    w: boxw,
                    h: 70,
                },
                PANEL,
            );
            c.text(42 + boxw, boxy + 12, "COMPLETED", 1, SECONDARY, 20);
            c.text(
                42 + boxw,
                boxy + 31,
                &ui.completed().to_string(),
                3,
                INK,
                12,
            );
            c.text(
                24,
                188,
                ui.status,
                1,
                if ui.project.is_some() { ACCENT } else { WARN },
                48,
            );
            if let Some(p) = &ui.project {
                c.text(24, 204, p.title(), 2, INK, (layout.w - 48) / 12);
                c.text(
                    24,
                    224,
                    &format!("CHECKPOINT REVISION {}", p.revision()),
                    1,
                    SECONDARY,
                    (layout.w - 48) / 6,
                );
            } else if ui.store.is_some() && ui.status == "NO LOCAL PROJECT" {
                c.button(layout.create(), "CREATE LOCAL PROJECT", true);
            }
            if !wide {
                c.text(24, 266, "PROVIDERS NOT CONNECTED", 2, INK, 26);
                c.text(24, 292, "LOCAL STATE ONLY", 1, SECONDARY, 42);
                c.text(24, 310, "NO BACKGROUND AGENTS RUNNING", 1, SECONDARY, 46);
            }
        }
        Route::Tasks => {
            let page = ui.page.min(ui.pages(layout) - 1);
            if let Some(p) = &ui.project {
                if p.tasks().is_empty() {
                    c.text(24, 112, "NO TASKS RECORDED", 2, INK, 26);
                    c.text(24, 140, "TASK EDITOR NOT IMPLEMENTED YET", 1, SECONDARY, 46);
                } else {
                    let start = page * layout.rows;
                    for (i, t) in p.tasks().iter().skip(start).take(layout.rows).enumerate() {
                        let y = 104 + i * 43;
                        c.box_(
                            Rect {
                                x: 24,
                                y,
                                w: layout.w - 48,
                                h: 36,
                            },
                            PANEL,
                        );
                        c.text(32, y + 5, t.title(), 1, INK, (layout.w - 64) / 6);
                        let label = format!("{:?}", t.state());
                        c.text(
                            32,
                            y + 20,
                            &label,
                            1,
                            if t.state() == TaskState::Completed {
                                ACCENT
                            } else {
                                SECONDARY
                            },
                            32,
                        );
                    }
                }
                c.text(
                    layout.w / 2 - 32,
                    layout.h - 100,
                    &format!("{}/{}", page + 1, ui.pages(layout)),
                    1,
                    SECONDARY,
                    12,
                );
                if page > 0 {
                    c.button(layout.previous(), "PREVIOUS", false);
                }
                if page + 1 < ui.pages(layout) {
                    c.button(layout.next(), "NEXT", false);
                }
            } else {
                c.text(24, 114, "NO LOCAL PROJECT", 2, INK, 26);
                c.text(24, 142, "CREATE ONE ON THE DASHBOARD.", 1, SECONDARY, 46);
            }
        }
        Route::About => {
            c.text(24, 114, "PHASE 1 FOUNDATION", 2, INK, 30);
            for (i, line) in [
                "RUST NATIVE STARTUP SURFACE",
                "APP PRIVATE PROJECT STORAGE",
                "NO PROVIDER INTEGRATIONS YET",
                "NO AGENT EXECUTION OR MCP YET",
                "OFFLINE UI - NO NETWORK REQUIRED",
            ]
            .iter()
            .enumerate()
            {
                c.text(24, 146 + i * 18, line, 1, SECONDARY, (layout.w - 48) / 6);
            }
            c.text(24, 246, "REAL DEVICE QA PENDING", 1, WARN, 46);
        }
    }
    for (r, rect) in layout.nav() {
        let label = match r {
            Route::Dashboard => "HOME",
            Route::Tasks => "TASKS",
            Route::About => "ABOUT",
        };
        c.button(rect, label, ui.route == r);
    }
    c
}

// Original, compact 5x7 ASCII bitmap alphabet, used solely for the
// bootstrap. A font-backed accessible UI is a later requirement.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [15, 16, 16, 16, 16, 16, 15],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [15, 16, 16, 19, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [31, 4, 4, 4, 4, 4, 31],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        ' ' => [0; 7],
        _ => [14, 17, 1, 6, 4, 0, 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_touch_and_draw_layout() {
        let ui = Ui::new(None);
        for (w, h) in [(360, 640), (1280, 720), (720, 1280)] {
            let v = Viewport::new(12, 24, w, h).unwrap();
            for (r, rect) in v.layout.nav() {
                let x = v.x + (rect.x + rect.w / 2) * v.w / v.layout.w;
                let y = v.y + (rect.y + rect.h / 2) * v.h / v.layout.h;
                let (cx, cy) = v.logical(x as f32, y as f32).unwrap();
                assert_eq!(ui.hit(v.layout, cx, cy), Some(Action::Navigate(r)));
            }
            assert_eq!(v.logical(f32::NAN, 0.0), None);
            assert_eq!(v.logical(0.0, 0.0), None);
        }
    }
    #[test]
    fn initial_dashboard_shows_no_fake_data_or_create_when_storage_unavailable() {
        let layout = Layout::for_view(360, 640);
        let ui = Ui::new(None);
        assert_eq!(ui.task_count(), 0);
        assert_eq!(ui.completed(), 0);
        assert_eq!(ui.hit(layout, 40, layout.create().y + 2), None);
        let frame = render(&ui, layout);
        assert_eq!(frame.pixels.len(), 360 * 640);
        assert!(frame.pixels.contains(&ACCENT));
        assert!(frame.pixels.contains(&INK));
    }
    #[test]
    fn create_local_project_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::for_view(360, 640);
        let mut first = Ui::new(Some(dir.path()));
        let rect = layout.create();
        let action = first.hit(layout, rect.x + 2, rect.y + 2).unwrap();
        assert_eq!(action, Action::CreateProject);
        first.activate(action, layout);
        assert_eq!(first.project.as_ref().unwrap().revision(), 1);
        let second = Ui::new(Some(dir.path()));
        assert_eq!(second.project.as_ref().unwrap().revision(), 1);
        assert_eq!(second.status, "LOCAL CHECKPOINT LOADED");
        assert_eq!(second.hit(layout, rect.x + 2, rect.y + 2), None);
    }
    #[test]
    fn route_state_serializes() {
        for r in [Route::Dashboard, Route::Tasks, Route::About] {
            assert_eq!(Route::from_byte(r.to_byte()), r);
        }
        assert_eq!(Route::from_byte(255), Route::Dashboard);
    }
    #[test]
    fn portrait_and_landscape_frames_are_bounded() {
        let mut ui = Ui::new(None);
        for (w, h) in [(360, 640), (640, 360)] {
            let l = Layout::for_view(w, h);
            for r in [Route::Dashboard, Route::Tasks, Route::About] {
                ui.activate(Action::Navigate(r), l);
                let c = render(&ui, l);
                assert_eq!(c.pixels.len(), w * h);
                assert_ne!(c.pixels[28 * w + 17], BG);
            }
        }
    }
}
