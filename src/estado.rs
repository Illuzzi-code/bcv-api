//! Estado compartido de la API: caché en memoria, reintentos y respaldo si el BCV falla.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::Mutex;

use crate::bcv::{obtener_tasa_remota, ErrorBcv, TasaUsd, URL_BCV, USER_AGENT};

/// Configuración del servidor y del scraping.
#[derive(Debug, Clone)]
pub struct Configuracion {
    /// URL de la página del BCV que se va a consultar.
    pub url_bcv: String,
    /// Tiempo que una tasa se considera fresca en caché.
    pub ttl_cache: Duration,
    /// Antigüedad máxima de una tasa en caché para devolverla si el BCV no responde.
    pub max_antiguedad: Duration,
    /// Timeout total de cada intento HTTP contra el BCV.
    pub timeout_http: Duration,
}

impl Default for Configuracion {
    fn default() -> Self {
        Self {
            url_bcv: URL_BCV.to_string(),
            ttl_cache: Duration::from_secs(300),
            max_antiguedad: Duration::from_secs(86_400),
            timeout_http: Duration::from_secs(20),
        }
    }
}

/// Error devuelto por la capa de servicio de la API.
#[derive(Debug, Error)]
pub enum ErrorApi {
    #[error("No se pudo obtener la tasa USD desde el BCV: {0}")]
    FuenteNoDisponible(#[from] ErrorBcv),
}

/// Respuesta pública del endpoint `/api/tasa/usd`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RespuestaTasa {
    /// Siempre `true` cuando la petición fue exitosa.
    pub ok: bool,
    /// Campos de la tasa (moneda, fuente, tasa, fecha valor, etc.).
    #[serde(flatten)]
    pub datos: TasaUsd,
    /// `true` si la respuesta se sirvió desde la caché local (no se consultó el BCV en esta petición).
    pub cache: bool,
    /// `true` si la caché superó su TTL y el BCV falló, por lo que se devuelve la última tasa conocida.
    pub obsoleta: bool,
    /// Edad de la tasa en caché, en segundos.
    pub edad_cache_segundos: u64,
    /// Segundos que faltan para que la tasa en caché expire.
    pub expira_en_segundos: u64,
    /// Aviso presente cuando se devuelve una tasa obsoleta por un fallo del BCV.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advertencia: Option<String>,
}

struct EntradaCache {
    datos: TasaUsd,
    obtenida_en: Instant,
}

struct Inner {
    cliente: Client,
    cache: Mutex<Option<EntradaCache>>,
    config: Configuracion,
}

/// Estado compartido (clonable y seguro entre tareas) que usan los handlers HTTP.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

impl AppState {
    /// Crea el estado y el cliente HTTP que consulta al BCV.
    pub fn nuevo(mut config: Configuracion) -> Result<Self, reqwest::Error> {
        if config.timeout_http.is_zero() {
            config.timeout_http = Duration::from_secs(20);
        }
        let timeout_conexion = config.timeout_http.min(Duration::from_secs(8));

        let cliente = Client::builder()
            .user_agent(USER_AGENT)
            .timeout(config.timeout_http)
            .connect_timeout(timeout_conexion)
            .build()?;

        Ok(Self {
            inner: Arc::new(Inner {
                cliente,
                cache: Mutex::new(None),
                config,
            }),
        })
    }

    /// Devuelve la tasa USD aplicando la política de caché.
    ///
    /// 1. Si hay una tasa fresca (edad menor al TTL), la devuelve sin consultar el BCV.
    /// 2. Si no, consulta el BCV (hasta 2 intentos) y actualiza la caché.
    /// 3. Si el BCV falla y existe una tasa en caché dentro de `max_antiguedad`,
    ///    la devuelve marcada con `obsoleta: true` y una advertencia.
    /// 4. Si no hay respaldo disponible, devuelve un error.
    ///
    /// El mutex se mantiene durante la consulta para que varias peticiones
    /// simultáneas no generen scraping duplicado contra el BCV.
    pub async fn obtener_tasa(&self) -> Result<RespuestaTasa, ErrorApi> {
        let mut cache = self.inner.cache.lock().await;
        let ahora = Instant::now();

        if let Some(entrada) = cache.as_ref() {
            let edad = ahora.saturating_duration_since(entrada.obtenida_en);
            if edad < self.inner.config.ttl_cache {
                tracing::debug!(
                    edad_segundos = edad.as_secs(),
                    "Tasa USD servida desde cache"
                );
                return Ok(self.armar_respuesta(entrada, edad, true, false, None));
            }
        }

        match self.consultar_bcv_con_reintentos().await {
            Ok(datos) => {
                tracing::info!(
                    tasa = %datos.tasa_texto,
                    fecha_valor = ?datos.fecha_valor,
                    "Tasa USD actualizada desde el BCV"
                );
                let entrada = EntradaCache {
                    datos,
                    obtenida_en: Instant::now(),
                };
                let respuesta = self.armar_respuesta(&entrada, Duration::ZERO, false, false, None);
                *cache = Some(entrada);
                Ok(respuesta)
            }
            Err(error) => {
                if let Some(entrada) = cache.as_ref() {
                    let edad = Instant::now().saturating_duration_since(entrada.obtenida_en);
                    if !self.inner.config.max_antiguedad.is_zero()
                        && edad <= self.inner.config.max_antiguedad
                    {
                        let advertencia = format!(
                            "No se pudo actualizar la tasa desde el BCV ({}). Se devuelve la ultima tasa obtenida.",
                            error
                        );
                        tracing::warn!(%advertencia, "Usando tasa en cache antigua");
                        return Ok(self.armar_respuesta(
                            entrada,
                            edad,
                            true,
                            true,
                            Some(advertencia),
                        ));
                    }
                }
                Err(ErrorApi::FuenteNoDisponible(error))
            }
        }
    }

    async fn consultar_bcv_con_reintentos(&self) -> Result<TasaUsd, ErrorBcv> {
        const MAX_INTENTOS: u8 = 2;
        let mut ultimo_error: Option<ErrorBcv> = None;

        for intento in 1..=MAX_INTENTOS {
            match obtener_tasa_remota(&self.inner.cliente, &self.inner.config.url_bcv).await {
                Ok(tasa) => return Ok(tasa),
                Err(error) => {
                    tracing::warn!(
                        intento,
                        max_intentos = MAX_INTENTOS,
                        error = %error,
                        "Fallo al consultar el BCV"
                    );
                    ultimo_error = Some(error);
                    if intento < MAX_INTENTOS {
                        tokio::time::sleep(Duration::from_millis(750)).await;
                    }
                }
            }
        }

        Err(ultimo_error.unwrap_or(ErrorBcv::RespuestaVacia))
    }

    fn armar_respuesta(
        &self,
        entrada: &EntradaCache,
        edad: Duration,
        desde_cache: bool,
        obsoleta: bool,
        advertencia: Option<String>,
    ) -> RespuestaTasa {
        let expira_en = if obsoleta {
            Duration::ZERO
        } else {
            self.inner.config.ttl_cache.saturating_sub(edad)
        };

        RespuestaTasa {
            ok: true,
            datos: entrada.datos.clone(),
            cache: desde_cache || obsoleta,
            obsoleta,
            edad_cache_segundos: edad.as_secs(),
            expira_en_segundos: expira_en.as_secs(),
            advertencia,
        }
    }
}
