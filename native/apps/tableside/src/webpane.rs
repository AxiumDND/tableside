use std::path::PathBuf;

use eframe::egui;
use tableside_core::beyond::{beyond_url_allowed, BEYOND_HOME};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

pub struct WebPane {
    pub context: WebContext,
    pub view: Option<WebView>,
    pub url: String,
    pub error: Option<String>,
}

impl WebPane {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            context: WebContext::new(Some(data_dir)),
            view: None,
            url: BEYOND_HOME.to_string(),
            error: None,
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
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub fn place(&self, rect: Option<egui::Rect>, pixels_per_point: f32) {
        let Some(view) = &self.view else { return };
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
            let _ = view.load_url(url);
        }
    }
}
