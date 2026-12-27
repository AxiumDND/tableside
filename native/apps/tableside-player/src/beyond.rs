use std::path::PathBuf;

use eframe::egui;
use tableside_core::beyond::{beyond_url_allowed, BEYOND_HOME, PHONE_USER_AGENT};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

pub struct BeyondPane {
    context: WebContext,
    view: Option<WebView>,
    pub error: Option<String>,
}

impl BeyondPane {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            context: WebContext::new(Some(data_dir)),
            view: None,
            error: None,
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
        match builder.build_as_child(frame) {
            Ok(view) => {
                let _ = view.set_visible(false);
                self.view = Some(view);
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub fn place(&self, rect: Option<egui::Rect>) {
        let Some(view) = &self.view else { return };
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
