use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use bcv_api::{crear_router, AppState, Configuracion};
use serde_json::Value;
use tokio::{net::TcpListener, sync::RwLock};

#[derive(Clone)]
struct MockState {
    html: Arc<RwLock<String>>,
    fallo: Arc<AtomicBool>,
    hits: Arc<AtomicUsize>,
}

fn html_bcv(valor: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="es"><head><meta charset="utf-8"><title>BCV</title></head>
<body>
  <div id="dolar" class="col-sm-12 col-xs-12 ">
    <div class="field-content">
      <div class="row recuadrotsmc">
        <div class="col-sm-6 col-xs-6"><span> USD</span></div>
        <div class="col-sm-6 col-xs-6 centrado textp"><strong class="strong-tb">{valor}</strong></div>
      </div>
    </div>
  </div>
  <div class="pull-right dinpro center">
    Fecha Valor: <span property="dc:date" datatype="xsd:dateTime" content="2026-12-28T00:00:00-04:00" class="date-display-single">Lunes, 28 Diciembre  2026</span>
  </div>
</body></html>"#
    )
}

async fn mock_bcv(State(estado): State<MockState>) -> Response {
    estado.hits.fetch_add(1, Ordering::SeqCst);
    if estado.fallo.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "BCV no disponible").into_response();
    }
    let html = estado.html.read().await.clone();
    Html(html).into_response()
}

async fn iniciar_mock(valor_inicial: &str) -> (String, MockState) {
    let estado = MockState {
        html: Arc::new(RwLock::new(html_bcv(valor_inicial))),
        fallo: Arc::new(AtomicBool::new(false)),
        hits: Arc::new(AtomicUsize::new(0)),
    };
    let app = Router::new()
        .route("/", get(mock_bcv))
        .with_state(estado.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{direccion}/"), estado)
}

async fn iniciar_api(url_bcv: String, ttl_segundos: u64, respaldo_segundos: u64) -> String {
    let configuracion = Configuracion {
        url_bcv,
        ttl_cache: Duration::from_secs(ttl_segundos),
        max_antiguedad: Duration::from_secs(respaldo_segundos),
        timeout_http: Duration::from_secs(5),
    };
    let estado = AppState::nuevo(configuracion).unwrap();
    let app = crear_router(estado);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{direccion}")
}

fn header_texto(respuesta: &reqwest::Response, nombre: header::HeaderName) -> String {
    respuesta
        .headers()
        .get(nombre)
        .and_then(|valor| valor.to_str().ok())
        .unwrap_or("")
        .to_string()
}

#[tokio::test]
async fn expone_tasa_redondeada_usa_cache_y_permite_cors() {
    let (mock_url, mock) = iniciar_mock("949,22260000").await;
    let api = iniciar_api(mock_url.clone(), 300, 3600).await;
    let cliente = reqwest::Client::new();

    let respuesta = cliente
        .get(format!("{api}/api/tasa/usd"))
        .send()
        .await
        .unwrap();
    assert_eq!(respuesta.status(), 200);
    assert_eq!(
        header_texto(&respuesta, header::ACCESS_CONTROL_ALLOW_ORIGIN),
        "*"
    );
    assert_eq!(header_texto(&respuesta, header::CACHE_CONTROL), "no-store");
    assert_eq!(
        header_texto(&respuesta, header::CONTENT_TYPE),
        "application/json"
    );

    let json: Value = respuesta.json().await.unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["moneda"], "USD");
    assert_eq!(json["tasa"].as_f64(), Some(949.22));
    assert_eq!(json["tasa_texto"], "949.22");
    assert_eq!(json["tasa_bcv"], "949,22260000");
    assert_eq!(json["fecha_valor"], "2026-12-28");
    assert_eq!(json["fecha_valor_texto"], "Lunes, 28 Diciembre 2026");
    assert_eq!(json["cache"], false);
    assert_eq!(json["obsoleta"], false);
    assert_eq!(json["edad_cache_segundos"].as_u64(), Some(0));
    assert_eq!(json["expira_en_segundos"].as_u64(), Some(300));
    assert!(json.get("advertencia").is_none());
    assert_eq!(json["url_fuente"], mock_url);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);

    // Segunda petición: debe salir de la caché sin volver a consultar al BCV.
    let segunda: Value = cliente
        .get(format!("{api}/api/tasa/usd"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(segunda["cache"], true);
    assert_eq!(segunda["obsoleta"], false);
    assert_eq!(segunda["tasa"].as_f64(), Some(949.22));
    assert_eq!(segunda["consultado_en"], json["consultado_en"]);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);

    // El alias versionado comparte la misma caché.
    let alias = cliente
        .get(format!("{api}/api/v1/tasa/usd"))
        .send()
        .await
        .unwrap();
    assert_eq!(alias.status(), 200);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);

    // Preflight CORS para llamadas desde una página web.
    let preflight = cliente
        .request(reqwest::Method::OPTIONS, format!("{api}/api/tasa/usd"))
        .header("Origin", "http://pagina-ejemplo.test")
        .header("Access-Control-Request-Method", "GET")
        .send()
        .await
        .unwrap();
    assert!(preflight.status().is_success());
    assert_eq!(
        header_texto(&preflight, header::ACCESS_CONTROL_ALLOW_ORIGIN),
        "*"
    );
    assert!(header_texto(&preflight, header::ACCESS_CONTROL_ALLOW_METHODS).contains("GET"));
}

#[tokio::test]
async fn devuelve_502_si_el_bcv_falla_sin_cache() {
    let (mock_url, mock) = iniciar_mock("949,22260000").await;
    mock.fallo.store(true, Ordering::SeqCst);
    let api = iniciar_api(mock_url, 300, 3600).await;

    let respuesta = reqwest::Client::new()
        .get(format!("{api}/api/tasa/usd"))
        .send()
        .await
        .unwrap();
    assert_eq!(respuesta.status(), 502);
    assert_eq!(
        header_texto(&respuesta, header::ACCESS_CONTROL_ALLOW_ORIGIN),
        "*"
    );

    let json: Value = respuesta.json().await.unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["error"]["codigo"], "bcv_no_disponible");
    assert!(json["error"]["mensaje"].as_str().unwrap().contains("BCV"));
    // Un intento inicial y un reintento.
    assert_eq!(mock.hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn sirve_la_ultima_tasa_en_cache_si_el_bcv_falla_despues_del_ttl() {
    let (mock_url, mock) = iniciar_mock("949,22260000").await;
    let api = iniciar_api(mock_url, 0, 3600).await;
    let cliente = reqwest::Client::new();

    let primera: Value = cliente
        .get(format!("{api}/api/tasa/usd"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(primera["tasa"].as_f64(), Some(949.22));
    assert_eq!(primera["cache"], false);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);

    mock.fallo.store(true, Ordering::SeqCst);
    let respuesta = cliente
        .get(format!("{api}/api/tasa/usd"))
        .send()
        .await
        .unwrap();
    assert_eq!(respuesta.status(), 200);

    let json: Value = respuesta.json().await.unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["tasa"].as_f64(), Some(949.22));
    assert_eq!(json["cache"], true);
    assert_eq!(json["obsoleta"], true);
    assert_eq!(json["expira_en_segundos"].as_u64(), Some(0));
    assert!(json["advertencia"]
        .as_str()
        .unwrap()
        .contains("No se pudo actualizar la tasa"));
    assert_eq!(mock.hits.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn rutas_auxiliares_y_404_en_json() {
    let (mock_url, mock) = iniciar_mock("949,22260000").await;
    let api = iniciar_api(mock_url, 300, 3600).await;
    let cliente = reqwest::Client::new();

    let salud: Value = cliente
        .get(format!("{api}/health"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(salud["ok"], true);
    assert_eq!(salud["servicio"], "bcv-api");

    let raiz: Value = cliente
        .get(format!("{api}/"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(raiz["servicio"], "bcv-api");
    assert_eq!(raiz["endpoints"]["tasa_usd"], "/api/tasa/usd");

    let respuesta = cliente
        .get(format!("{api}/no-existe"))
        .send()
        .await
        .unwrap();
    assert_eq!(respuesta.status(), 404);
    assert_eq!(
        header_texto(&respuesta, header::ACCESS_CONTROL_ALLOW_ORIGIN),
        "*"
    );
    let json: Value = respuesta.json().await.unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["error"]["codigo"], "ruta_no_encontrada");

    // Ninguna de estas rutas debe consultar al BCV.
    assert_eq!(mock.hits.load(Ordering::SeqCst), 0);
}
