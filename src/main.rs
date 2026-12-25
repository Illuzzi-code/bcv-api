use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use bcv_api::{crear_router, AppState, Configuracion, URL_BCV};
use clap::Parser;
use serde_json::json;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

/// API local con la tasa USD publicada por el Banco Central de Venezuela (BCV).
#[derive(Debug, Parser)]
#[command(
    name = "bcv-api",
    version,
    about = "API local con la tasa USD del Banco Central de Venezuela (BCV), redondeada a 2 decimales",
    long_about = None,
    after_help = "Ejemplos:\n  bcv-api.exe\n  bcv-api.exe --port 8080\n  bcv-api.exe --host 0.0.0.0 --port 3000\n  bcv-api.exe --once"
)]
struct Cli {
    /// Direccion IP donde escuchara la API (usa 0.0.0.0 para acceder desde otros dispositivos)
    #[arg(long, env = "BCV_HOST", default_value = "127.0.0.1")]
    host: IpAddr,

    /// Puerto HTTP de la API
    #[arg(long, env = "BCV_PORT", default_value_t = 3000)]
    port: u16,

    /// Segundos que se reutiliza la tasa en cache (0 = consultar siempre al BCV)
    #[arg(long, env = "BCV_CACHE_TTL_SECS", default_value_t = 300)]
    ttl: u64,

    /// Antiguedad maxima en segundos de una tasa en cache para devolverla si el BCV falla (0 = desactivado)
    #[arg(long, env = "BCV_STALE_MAX_SECS", default_value_t = 86_400)]
    stale_max: u64,

    /// URL de la pagina del BCV a consultar
    #[arg(long, env = "BCV_URL", default_value = URL_BCV)]
    url: String,

    /// Consulta la tasa una sola vez, imprime el JSON y termina (no inicia el servidor)
    #[arg(long)]
    once: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    iniciar_logs(cli.once);

    if cli.port == 0 {
        bail!("El puerto debe estar entre 1 y 65535.");
    }
    if cli.url.trim().is_empty() {
        bail!("La URL del BCV (--url / BCV_URL) no puede estar vacia.");
    }

    let configuracion = Configuracion {
        url_bcv: cli.url.trim().to_string(),
        ttl_cache: Duration::from_secs(cli.ttl),
        max_antiguedad: Duration::from_secs(cli.stale_max),
        timeout_http: Duration::from_secs(20),
    };
    let estado =
        AppState::nuevo(configuracion).context("No se pudo inicializar el cliente HTTP")?;

    if cli.once {
        return consultar_una_vez(estado).await;
    }

    let direccion = SocketAddr::new(cli.host, cli.port);
    let listener = TcpListener::bind(direccion).await.with_context(|| {
        format!(
            "No se pudo abrir {direccion}. Puede que el puerto ya este en uso; prueba con --port 3001."
        )
    })?;
    let direccion_local = listener.local_addr()?;

    imprimir_banner(&cli, direccion_local);

    let app = crear_router(estado);
    axum::serve(listener, app)
        .with_graceful_shutdown(apagar())
        .await
        .context("El servidor HTTP se detuvo por un error")?;

    println!("Servidor detenido. Hasta luego!");
    Ok(())
}

async fn consultar_una_vez(estado: AppState) -> Result<()> {
    match estado.obtener_tasa().await {
        Ok(respuesta) => {
            println!("{}", serde_json::to_string_pretty(&respuesta)?);
            Ok(())
        }
        Err(error) => {
            let cuerpo = json!({
                "ok": false,
                "error": {
                    "codigo": "bcv_no_disponible",
                    "mensaje": error.to_string()
                }
            });
            eprintln!("{}", serde_json::to_string_pretty(&cuerpo)?);
            std::process::exit(1);
        }
    }
}

fn iniciar_logs(modo_once: bool) {
    let filtro = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        if modo_once {
            EnvFilter::new("bcv_api=warn")
        } else {
            EnvFilter::new("bcv_api=info,tower_http=info")
        }
    });
    tracing_subscriber::fmt()
        .with_env_filter(filtro)
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_ansi(false)
        .compact()
        .init();
}

fn imprimir_banner(cli: &Cli, direccion: SocketAddr) {
    let base = if direccion.ip().is_unspecified() {
        format!("http://127.0.0.1:{}", direccion.port())
    } else {
        format!("http://{direccion}")
    };

    println!();
    println!(
        "bcv-api v{} - tasa USD del Banco Central de Venezuela (BCV)",
        env!("CARGO_PKG_VERSION")
    );
    if direccion.ip().is_unspecified() {
        println!("Escuchando en: {direccion} (todas las interfaces de red)");
        println!("Acceso local:  {base}");
        println!("En tu red:     http://IP-DE-ESTA-PC:{}", direccion.port());
    } else {
        println!("Escuchando en: {base}");
    }
    println!("Tasa USD:      {base}/api/tasa/usd");
    println!("Salud:         {base}/health");
    println!("Informacion:   {base}/");
    println!(
        "Cache:         {} s (respaldo si el BCV falla: {} s)",
        cli.ttl, cli.stale_max
    );
    if !direccion.ip().is_loopback() && !direccion.ip().is_unspecified() {
        println!("Aviso: la API quedo accesible desde la red local; no la expongas a Internet sin HTTPS.");
    }
    println!("Presiona Ctrl+C para detenerla.");
    println!();
}

#[cfg(unix)]
async fn apagar() {
    use tokio::signal::unix::{signal, SignalKind};

    let mut terminar = match signal(SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(error) => {
            eprintln!("No se pudo instalar el manejador de SIGTERM: {error}");
            let _ = tokio::signal::ctrl_c().await;
            return;
        }
    };

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminar.recv() => {}
    }
}

#[cfg(not(unix))]
async fn apagar() {
    let _ = tokio::signal::ctrl_c().await;
}
