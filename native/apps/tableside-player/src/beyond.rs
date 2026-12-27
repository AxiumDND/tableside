use std::path::PathBuf;

use eframe::egui;
use tableside_core::beyond::{beyond_url_allowed, BEYOND_HOME, PHONE_USER_AGENT};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;

pub struct BeyondPane {
    context: WebContext,
    view: Option<WebView>,
    pub error: Option<String>,
    #[cfg(target_os = "linux")]
    gtk_window: Option<gtk::Window>,
}

impl BeyondPane {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            context: WebContext::new(Some(data_dir)),
            view: None,
            error: None,
            #[cfg(target_os = "linux")]
            gtk_window: None,
        }
    }

    pub fn ensure(&mut self, frame: &eframe::Frame) {
        if self.view.is_some() {
            return;
        }
        #[cfg(target_os = "linux")]
        {
            let _ = gtk::init();
        }
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_url(BEYOND_HOME)
            .with_user_agent(PHONE_USER_AGENT)
            .with_navigation_handler(|url| beyond_url_allowed(&url));
        #[cfg(target_os = "linux")]
        if linux_wayland() {
            match build_wayland(builder) {
                Ok((view, window)) => {
                    self.view = Some(view);
                    self.gtk_window = Some(window);
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
            return;
        }
        match builder.build_as_child(frame) {
            Ok(view) => {
                let _ = view.set_visible(false);
                self.view = Some(view);
                self.error = None;
            }
            Err(error) => {
                #[cfg(target_os = "linux")]
                {
                    let builder = WebViewBuilder::new_with_web_context(&mut self.context)
                        .with_url(BEYOND_HOME)
                        .with_user_agent(PHONE_USER_AGENT)
                        .with_navigation_handler(|url| beyond_url_allowed(&url));
                    match build_wayland(builder) {
                        Ok((view, window)) => {
                            self.view = Some(view);
                            self.gtk_window = Some(window);
                            self.error = None;
                            return;
                        }
                        Err(fallback) => {
                            self.error = Some(format!("{error}; {fallback}"));
                            return;
                        }
                    }
                }
                #[cfg(not(target_os = "linux"))]
                {
                    self.error = Some(error.to_string());
                }
            }
        }
    }

    pub fn place(&self, rect: Option<egui::Rect>) {
        let Some(view) = &self.view else { return };
        #[cfg(target_os = "linux")]
        if let Some(window) = &self.gtk_window {
            use gtk::prelude::*;
            if let Some(rect) = rect {
                window.resize(rect.width().max(280.0) as i32, rect.height().max(360.0) as i32);
                let _ = view.set_bounds(Rect {
                    position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
                    size: wry::dpi::LogicalSize::new(rect.width() as f64, rect.height() as f64).into(),
                });
                window.show_all();
            } else {
                window.hide();
            }
            return;
        }
        let Some(rect) = rect else {
            let _ = view.set_visible(false);
            return;
        };
        let bounds = Rect {
            position: wry::dpi::LogicalPosition::new(rect.min.x as f64, rect.min.y as f64).into(),
            size: wry::dpi::LogicalSize::new(rect.width() as f64, rect.height() as f64).into(),
        };
        let _ = view.set_bounds(bounds);
        let _ = view.set_visible(true);
    }

    pub fn go(&self, url: &str) {
        if let Some(view) = &self.view {
            if beyond_url_allowed(url) {
                let _ = view.load_url(url);
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn build_wayland(builder: WebViewBuilder<'_>) -> Result<(WebView, gtk::Window), String> {
    use gtk::prelude::*;
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("D&D Beyond");
    window.set_default_size(420, 780);
    let fixed = gtk::Fixed::new();
    window.add(&fixed);
    let view = builder
        .with_bounds(Rect {
            position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
            size: wry::dpi::LogicalSize::new(420.0, 780.0).into(),
        })
        .build_gtk(&fixed)
        .map_err(|error| error.to_string())?;
    window.show_all();
    Ok((view, window))
}

#[cfg(target_os = "linux")]
fn linux_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("XDG_SESSION_TYPE")
            .map(|value| value.eq_ignore_ascii_case("wayland"))
            .unwrap_or_else(|_| std::env::var_os("DISPLAY").is_none())
}
