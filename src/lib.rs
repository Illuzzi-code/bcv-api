//! `bcv-api`: scraping de la tasa USD del BCV, caché y API HTTP local.

pub mod bcv;
pub mod estado;
pub mod http;

pub use bcv::{ErrorBcv, TasaUsd, URL_BCV};
pub use estado::{AppState, Configuracion, ErrorApi, RespuestaTasa};
pub use http::crear_router;
