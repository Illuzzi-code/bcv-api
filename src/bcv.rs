//! Scraping y parseo de la tasa USD publicada en la página del BCV.

use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::{
    header::{ACCEPT, ACCEPT_LANGUAGE},
    Client,
};
use rust_decimal::{Decimal, RoundingStrategy};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Página oficial del Banco Central de Venezuela desde donde se extrae la tasa.
pub const URL_BCV: &str = "https://www.bcv.org.ve/";

/// User-Agent de navegador: el sitio del BCV puede devolver respuestas incompletas a clientes sin User-Agent.
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Errores que pueden ocurrir al consultar o interpretar la página del BCV.
#[derive(Debug, Error)]
pub enum ErrorBcv {
    #[error("no se pudo conectar con el BCV: {0}")]
    Http(#[from] reqwest::Error),

    #[error("el BCV respondio con estado HTTP {0}")]
    EstadoHttp(reqwest::StatusCode),

    #[error("la respuesta del BCV llego vacia")]
    RespuestaVacia,

    #[error("la pagina del BCV no contiene el bloque de la tasa USD (#dolar)")]
    BloqueDolarNoEncontrado,

    #[error("la pagina del BCV no contiene el valor de la tasa USD")]
    TasaNoEncontrada,

    #[error("el valor de la tasa USD publicado por el BCV no es un numero valido: '{0}'")]
    TasaInvalida(String),
}

/// Tasa USD ya redondeada a 2 decimales, junto con los datos de respaldo del BCV.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TasaUsd {
    /// Moneda de la tasa; siempre `"USD"`.
    pub moneda: String,
    /// Institución que publica la tasa.
    pub fuente: String,
    /// Tasa redondeada a 2 decimales (half-up), lista para usar en JSON.
    pub tasa: f64,
    /// La misma tasa con exactamente 2 decimales, como texto (por ejemplo `"949.22"`).
    pub tasa_texto: String,
    /// Valor original publicado por el BCV, sin redondear (por ejemplo `"949,22260000"`).
    pub tasa_bcv: String,
    /// Fecha valor en formato ISO `YYYY-MM-DD`.
    pub fecha_valor: Option<String>,
    /// Fecha valor tal como la muestra la página del BCV.
    pub fecha_valor_texto: Option<String>,
    /// Momento (UTC, ISO 8601) en que se consultó la página del BCV.
    pub consultado_en: String,
    /// URL desde la que se obtuvo la información.
    pub url_fuente: String,
}

impl TasaUsd {
    /// Extrae la tasa USD del HTML del BCV y la redondea a 2 decimales.
    ///
    /// Busca el bloque `#dolar` (el que muestra la etiqueta `USD`) y toma su
    /// `strong.strong-tb`. La fecha valor se toma del primer `span[property="dc:date"]`
    /// ubicado en el bloque `Fecha Valor`.
    pub fn desde_html(html: &str, url_fuente: &str) -> Result<Self, ErrorBcv> {
        let documento = Html::parse_document(html);

        let sel_bloque = selector("#dolar");
        let bloque = documento
            .select(&sel_bloque)
            .next()
            .ok_or(ErrorBcv::BloqueDolarNoEncontrado)?;

        let sel_valor = selector("strong.strong-tb");
        let elemento_valor = bloque
            .select(&sel_valor)
            .next()
            .ok_or(ErrorBcv::TasaNoEncontrada)?;
        let tasa_bcv = texto_limpio(&elemento_valor);
        if tasa_bcv.is_empty() {
            return Err(ErrorBcv::TasaNoEncontrada);
        }

        let valor = parsear_decimal_bcv(&tasa_bcv)?;
        if valor <= Decimal::ZERO {
            return Err(ErrorBcv::TasaInvalida(tasa_bcv));
        }

        // Redondeo "half-up" (alejándose del cero) con aritmética decimal exacta.
        let redondeada = valor.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        let tasa_texto = format!("{redondeada:.2}");
        let tasa = tasa_texto
            .parse::<f64>()
            .map_err(|_| ErrorBcv::TasaInvalida(tasa_bcv.clone()))?;

        let (fecha_valor, fecha_valor_texto) = extraer_fecha_valor(&documento);

        Ok(Self {
            moneda: "USD".to_string(),
            fuente: "Banco Central de Venezuela (BCV)".to_string(),
            tasa,
            tasa_texto,
            tasa_bcv,
            fecha_valor,
            fecha_valor_texto,
            consultado_en: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            url_fuente: url_fuente.to_string(),
        })
    }
}

/// Descarga la página del BCV y devuelve la tasa USD ya redondeada a 2 decimales.
pub async fn obtener_tasa_remota(cliente: &Client, url: &str) -> Result<TasaUsd, ErrorBcv> {
    let respuesta = cliente
        .get(url)
        .header(
            ACCEPT,
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header(ACCEPT_LANGUAGE, "es-VE,es;q=0.9,en;q=0.8")
        .send()
        .await?;

    let estado = respuesta.status();
    if !estado.is_success() {
        return Err(ErrorBcv::EstadoHttp(estado));
    }

    let url_final = respuesta.url().to_string();
    let html = respuesta.text().await?;
    if html.trim().is_empty() {
        return Err(ErrorBcv::RespuestaVacia);
    }

    TasaUsd::desde_html(&html, &url_final)
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|_| panic!("selector CSS invalido: {css}"))
}

fn texto_limpio(elemento: &ElementRef<'_>) -> String {
    let texto = elemento.text().collect::<Vec<_>>().join(" ");
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extraer_fecha_valor(documento: &Html) -> (Option<String>, Option<String>) {
    let sel_especifico = selector("div.pull-right span[property=\"dc:date\"]");
    let sel_generico = selector("span[property=\"dc:date\"]");

    let mut span = documento.select(&sel_especifico).next();
    if span.is_none() {
        span = documento.select(&sel_generico).next();
    }
    let Some(span) = span else {
        return (None, None);
    };

    let contenido = span.value().attr("content").map(str::trim).unwrap_or("");
    let fecha_valor = DateTime::parse_from_rfc3339(contenido)
        .ok()
        .map(|fecha| fecha.date_naive().format("%Y-%m-%d").to_string())
        .or_else(|| {
            let candidato = contenido.get(..10)?;
            (candidato.len() == 10).then(|| candidato.to_string())
        });

    let texto = texto_limpio(&span);
    let fecha_valor_texto = (!texto.is_empty()).then_some(texto);
    (fecha_valor, fecha_valor_texto)
}

fn parsear_decimal_bcv(texto: &str) -> Result<Decimal, ErrorBcv> {
    let numero: String = texto
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(*c, '.' | ',' | '-' | '+'))
        .collect();
    if numero.is_empty() {
        return Err(ErrorBcv::TasaInvalida(texto.to_string()));
    }

    let normalizado = normalizar_numero(&numero);
    normalizado
        .parse::<Decimal>()
        .map_err(|_| ErrorBcv::TasaInvalida(texto.to_string()))
}

/// Normaliza separadores decimales/miles aceptando formato venezolano (`1.234,56`),
/// formato inglés (`1,234.56`) y formato con coma o punto decimal simple.
fn normalizar_numero(numero: &str) -> String {
    let ultima_coma = numero.rfind(',');
    let ultimo_punto = numero.rfind('.');

    match (ultima_coma, ultimo_punto) {
        (Some(coma), Some(punto)) => {
            if coma > punto {
                numero.replace('.', "").replace(',', ".")
            } else {
                numero.replace(',', "")
            }
        }
        (Some(_), None) => {
            if numero.matches(',').count() == 1 {
                numero.replace(',', ".")
            } else {
                numero.replace(',', "")
            }
        }
        (None, Some(_)) => {
            if numero.matches('.').count() > 1 {
                numero.replace('.', "")
            } else {
                numero.to_string()
            }
        }
        (None, None) => numero.to_string(),
    }
}
