use std::path::PathBuf;

use eframe::egui;
use tableside_core::beyond::{beyond_url_allowed, BEYOND_HOME};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;

#[derive(Default)]
pub struct NoteWebState {
    pub initialized: bool,
    pub note: Option<(PathBuf, String)>,
    pub saved: Option<String>,
    pub draft: String,
    pub error: Option<String>,
}

pub struct WebPane {
    pub note: NoteWebState,
    pub context: WebContext,
    pub view: Option<WebView>,
    pub url: String,
    pub error: Option<String>,
    #[cfg(target_os = "linux")]
    gtk_window: Option<gtk::Window>,
}

impl WebPane {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            note: NoteWebState::default(),
            context: WebContext::new(Some(data_dir)),
            view: None,
            url: BEYOND_HOME.to_string(),
            error: None,
            #[cfg(target_os = "linux")]
            gtk_window: None,
        }
    }

    pub fn ensure(&mut self, frame: &eframe::Frame, phone: bool) {
        if self.view.is_some() {
            return;
        }
        #[cfg(target_os = "linux")]
        {
            let _ = gtk::init();
        }
        let user_agent = if phone {
            tableside_core::beyond::PHONE_USER_AGENT
        } else {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36"
        };
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_url(&self.url)
            .with_user_agent(user_agent)
            .with_navigation_handler(|url| beyond_url_allowed(&url));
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
                        .with_url(&self.url)
                        .with_user_agent(user_agent)
                        .with_navigation_handler(|url| beyond_url_allowed(&url));
                    match build_linux_window(builder) {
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

    pub fn place(&self, rect: Option<egui::Rect>, pixels_per_point: f32) {
        let Some(view) = &self.view else { return };
        #[cfg(target_os = "linux")]
        if let Some(window) = &self.gtk_window {
            use gtk::prelude::*;
            if rect.is_some() {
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
        let _ = pixels_per_point;
        let _ = view.set_bounds(bounds);
        let _ = view.set_visible(true);
    }

    pub fn go(&mut self, url: &str) {
        if !beyond_url_allowed(url) {
            self.error = Some("That page is outside the D&D Beyond allowlist.".into());
            return;
        }
        self.url = url.to_string();
        if let Some(view) = &self.view {
            self.error = None;
            let _ = view.load_url(url);
        }
    }
}

#[cfg(target_os = "linux")]
fn build_linux_window(builder: WebViewBuilder<'_>) -> Result<(WebView, gtk::Window), String> {
    use gtk::prelude::*;
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("Web sheet");
    window.set_default_size(900, 700);
    let fixed = gtk::Fixed::new();
    window.add(&fixed);
    let view = builder
        .with_bounds(Rect {
            position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
            size: wry::dpi::LogicalSize::new(900.0, 700.0).into(),
        })
        .build_gtk(&fixed)
        .map_err(|error| error.to_string())?;
    window.show_all();
    Ok((view, window))
}
