//! Relm4 toolkit adapter for Andriel's Widget Framework.
//!
//! This crate provides integration between `awf` services and the
//! [Relm4](https://relm4.org/) GUI framework (GTK4-based), allowing any
//! AWF service to integrateseamlessly with the relm4 runtime.
//!
//! # Example
//!
//! ```rust,ignore
//! use awf::brightness::{BrightnessService, BrightnessEvent};
//! use relm4::prelude::*;
//!
//! struct App {
//!     service: Arc<BrightnessService>,
//!     brightness: Option<f64>,
//! }
//!
//! #[derive(Debug)]
//! enum Msg {
//!     Brightness(BrightnessEvent),
//!     SetBrightness(f64),
//! }
//!
//! #[relm4::component]
//! impl SimpleComponent for App {
//!     type Init = ();
//!     type Input = Msg;
//!     type Output = ();
//!
//!     view! {
//!         gtk::Window {
//!             set_title: Some("Brightness Control"),
//!
//!             gtk::Box {
//!                 set_orientation: gtk::Orientation::Vertical,
//!
//!                 gtk::Label {
//!                     #[watch]
//!                     set_label: &format!("Brightness: {:.0}%",
//!                         model.brightness.unwrap_or(0.0) * 100.0),
//!                 },
//!
//!                 gtk::Scale {
//!                     set_range: (0.0, 1.0),
//!                     #[watch]
//!                     set_value: model.brightness.unwrap_or(0.0),
//!                     connect_value_changed[sender] => move |scale| {
//!                         sender.input(Msg::SetBrightness(scale.value()));
//!                     },
//!                 },
//!             }
//!         }
//!     }
//!
//!     fn init(
//!         _init: Self::Init,
//!         root: Self::Root,
//!         sender: ComponentSender<Self>,
//!     ) -> ComponentParts<Self> {
//!         let service = Arc::new(BrightnessService::new().await);
//!         relm4::spawn(service.clone().run_owned());

//!
//!         // Subscribe to brightness events
//!         awf_relm4::subscribe(&*service, sender.clone(), Msg::Brightness);
//!
//!         let model = Self {
//!             service,
//!             brightness: None,
//!         };
//!
//!         let widgets = view_output!();
//!         ComponentParts { model, widgets }
//!     }
//!
//!     fn update(&mut self, msg: Self::Input, _sender: ComponentSender<Self>) {
//!         match msg {
//!             Msg::Brightness(event) => match event {
//!                 BrightnessEvent::Changed { percentage, .. } => {
//!                     self.brightness = Some(percentage);
//!                 }
//!                 BrightnessEvent::Unavailable => {
//!                     self.brightness = None;
//!                 }
//!                 BrightnessEvent::Error(e) => {
//!                     eprintln!("Brightness error: {}", e);
//!                 }
//!             },
//!             Msg::SetBrightness(value) => {
//!                 // Send command to service
//!                 let service = self.service.clone();
//!                 relm4::spawn(async move {
//!                     let _ = service.send(BrightnessCommand::Set(value)).await;
//!                 });
//!             }
//!         }
//!     }
//! }
//! ```

mod bridge;

pub use bridge::{subscribe, subscribe_auto, subscribe_with_handle, ServiceHandle};
