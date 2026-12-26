//! Native Android lifecycle and CPU-rendered Phase 1 dashboard.

#[cfg(any(test, target_os = "android"))]
mod ui;

#[cfg(feature = "authenticated-git")]
pub mod credential_read;

pub fn state_schema_version() -> u32 {
    rescue_core::SCHEMA_VERSION
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    use android_activity::input::{InputEvent, MotionAction};
    use android_activity::{InputStatus, MainEvent, PollEvent};
    use ndk::hardware_buffer_format::HardwareBufferFormat;
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("AgentRescue")
            .with_max_level(log::LevelFilter::Info),
    );
    log::info!(
        "Agent Rescue native activity started, state schema {}",
        state_schema_version()
    );
    let path = app.internal_data_path().map(|p| p.join("state"));
    let mut ui = ui::Ui::new(path.as_deref());
    let mut stopped = false;
    let mut viewport: Option<ui::Viewport> = None;
    let mut pressed: Option<ui::Action> = None;
    while !stopped {
        app.poll_events(None, |event| {
            let redraw = match event {
                PollEvent::Main(MainEvent::Destroy) => {
                    stopped = true;
                    false
                }
                PollEvent::Main(MainEvent::InitWindow { .. }) => {
                    if let Some(window) = app.native_window()
                        && let Err(e) = window.set_buffers_geometry(
                            0,
                            0,
                            Some(HardwareBufferFormat::R8G8B8A8_UNORM),
                        )
                    {
                        log::warn!("Could not set window format: {e}");
                    }
                    true
                }
                PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                    viewport = None;
                    pressed = None;
                    false
                }
                PollEvent::Main(MainEvent::Resume { loader, .. }) => {
                    if let Some(state) = loader.load()
                        && let Some(&byte) = state.first()
                    {
                        ui.navigate(ui::Route::from_byte(byte));
                    }
                    ui.refresh();
                    true
                }
                PollEvent::Main(MainEvent::SaveState { saver, .. }) => {
                    let data: &'static [u8] = match ui.route.to_byte() {
                        1 => &[1],
                        2 => &[2],
                        3 => &[3],
                        _ => &[0],
                    };
                    saver.store(data);
                    false
                }
                PollEvent::Main(MainEvent::InputAvailable) => {
                    let mut repaint = false;
                    if let Ok(mut iter) = app.input_events_iter() {
                        while iter.next(|event| {
                            if let InputEvent::MotionEvent(m) = event {
                                let action = if m.pointer_count() == 1 {
                                    let pointer = m.pointer_at_index(0);
                                    viewport.and_then(|v| {
                                        v.logical(pointer.x(), pointer.y())
                                            .and_then(|(x, y)| ui.hit(v.layout, x, y))
                                    })
                                } else {
                                    None
                                };
                                match m.action() {
                                    MotionAction::Down => pressed = action,
                                    MotionAction::Up => {
                                        if let Some(v) = viewport
                                            && let Some(a) = action.filter(|a| Some(*a) == pressed)
                                        {
                                            ui.activate(a, v.layout);
                                            repaint = true;
                                        }
                                        pressed = None;
                                    }
                                    MotionAction::Cancel | MotionAction::PointerDown => {
                                        pressed = None
                                    }
                                    MotionAction::Move if pressed != action => pressed = None,
                                    _ => {}
                                }
                                InputStatus::Handled
                            } else {
                                InputStatus::Unhandled
                            }
                        }) {}
                    }
                    repaint
                }
                PollEvent::Main(
                    MainEvent::WindowResized { .. }
                    | MainEvent::ContentRectChanged { .. }
                    | MainEvent::ConfigChanged { .. },
                ) => {
                    pressed = None;
                    true
                }
                PollEvent::Main(MainEvent::RedrawNeeded { .. } | MainEvent::GainedFocus) => true,
                PollEvent::Main(MainEvent::Pause | MainEvent::LostFocus) => {
                    pressed = None;
                    false
                }
                _ => false,
            };
            if redraw {
                viewport = draw(&app, &ui);
            }
        });
    }
    log::info!("Agent Rescue native activity stopped");
}

#[cfg(target_os = "android")]
fn draw(app: &android_activity::AndroidApp, ui: &ui::Ui) -> Option<ui::Viewport> {
    use ndk::hardware_buffer_format::HardwareBufferFormat;
    let window = app.native_window()?;
    let mut buffer = match window.lock(None) {
        Ok(buffer) => buffer,
        Err(e) => {
            log::warn!("Window unavailable: {e}");
            return None;
        }
    };
    if !matches!(
        buffer.format(),
        HardwareBufferFormat::R8G8B8A8_UNORM | HardwareBufferFormat::R8G8B8X8_UNORM
    ) {
        log::warn!("Unsupported window format: {:?}", buffer.format());
        return None;
    }
    let w = buffer.width() as usize;
    let h = buffer.height() as usize;
    let rect = app.content_rect();
    let x = rect.left.max(0) as usize;
    let y = rect.top.max(0) as usize;
    let right = (rect.right.max(0) as usize).min(w);
    let bottom = (rect.bottom.max(0) as usize).min(h);
    let view = if right > x && bottom > y {
        ui::Viewport::new(x, y, right - x, bottom - y)?
    } else {
        ui::Viewport::new(0, 0, w, h)?
    };
    let canvas = ui::render(ui, view.layout);
    let xs: Vec<_> = (0..w)
        .map(|x| {
            if x >= view.x && x < view.x + view.w {
                Some((x - view.x) * canvas.w / view.w)
            } else {
                None
            }
        })
        .collect();
    for (y, line) in buffer.lines()?.enumerate() {
        let cy = if y >= view.y && y < view.y + view.h {
            Some((y - view.y) * canvas.h / view.h)
        } else {
            None
        };
        for (x, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate().take(w) {
            let color = match (xs[x], cy) {
                (Some(cx), Some(cy)) => canvas.pixels[cy * canvas.w + cx],
                _ => [13, 20, 32, 255],
            };
            for (byte, value) in pixel.iter_mut().zip(color) {
                byte.write(value);
            }
        }
    }
    Some(view)
}
