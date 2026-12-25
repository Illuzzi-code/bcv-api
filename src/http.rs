//! Rutas HTTP de la API (Axum) con CORS habilitado para navegadores y apps.

use axum::{
    extract::State,
    http::{header, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use tower_http::{
    cors::{Any, CorsLayer},
    trace::{DefaultMakeSpan, DefaultOnResponse, TraceLayer},
};
use tracing::Level;

use crate::estado::AppState;

/// Construye el router completo de la API.
///
/// Endpoints:
/// - `GET /` — información del servicio y lista de endpoints.
/// - `GET /health` — chequeo de vida del servidor (no consulta al BCV).
/// - `GET /api/tasa/usd` — tasa USD del BCV redondeada a 2 decimales.
/// - `GET /api/v1/tasa/usd` — alias versionado del anterior.
pub fn crear_router(estado: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::HEAD, Method::OPTIONS])
        .allow_headers(Any);

    Router::new()
        .route("/", get(raiz))
        .route("/health", get(salud))
        .route("/api/tasa/usd", get(tasa_usd))
        .route("/api/v1/tasa/usd", get(tasa_usd))
        .fallback(no_encontrado)
        .layer(cors)
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().level(Level::INFO))
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .with_state(estado)
}

async fn raiz() -> Json<Value> {
    Json(json!({
        "servicio": "bcv-api",
        "version": env!("CARGO_PKG_VERSION"),
        "descripcion": "API con la tasa USD publicada por el Banco Central de Venezuela (BCV), redondeada a 2 decimales.",
        "endpoints": {
            "tasa_usd": "/api/tasa/usd",
            "tasa_usd_v1": "/api/v1/tasa/usd",
            "salud": "/health"
        }
    }))
}

async fn salud() -> Json<Value> {
    Json(json!({
        "ok": true,
        "servicio": "bcv-api",
        "version": env!("CARGO_PKG_VERSION"),
        "hora": Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
    }))
}

async fn tasa_usd(State(estado): State<AppState>) -> Response {
    match estado.obtener_tasa().await {
        Ok(respuesta) => respuesta_json(StatusCode::OK, &respuesta),
        Err(error) => {
            tracing::error!(error = %error, "No se pudo obtener la tasa USD del BCV");
            let cuerpo = json!({
                "ok": false,
                "error": {
                    "codigo": "bcv_no_disponible",
                    "mensaje": error.to_string()
                }
            });
            respuesta_json(StatusCode::BAD_GATEWAY, &cuerpo)
        }
    }
}

async fn no_encontrado() -> Response {
    let cuerpo = json!({
        "ok": false,
        "error": {
            "codigo": "ruta_no_encontrada",
            "mensaje": "Ruta no encontrada. Consulta GET / para ver los endpoints disponibles."
        }
    });
    respuesta_json(StatusCode::NOT_FOUND, &cuerpo)
}

fn respuesta_json<T: Serialize>(estado: StatusCode, cuerpo: &T) -> Response {
    let mut respuesta = (estado, Json(cuerpo)).into_response();
    respuesta
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    respuesta
}
