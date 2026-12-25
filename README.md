# bcv-api — Tasa USD del BCV como API local en Rust

Aplicación en Rust que scrapea `https://www.bcv.org.ve/`, extrae la tasa **USD** del bloque `#dolar` (el que muestra la etiqueta `USD`), la **redondea a 2 decimales** con aritmética decimal exacta y la expone mediante una **API HTTP local** con CORS habilitado.

Incluye el ejecutable ya compilado `bcv-api.exe` para Windows x64, una página de demostración (`ejemplo.html`) y scripts de prueba directa. No necesitas tener Rust instalado para usar el `.exe`.

## Descarga directa (release)

Si solo quieres usar la API sin compilar nada, descarga la versión ya compilada desde **GitHub Releases**:

- **[bcv-api-windows-x64.zip](https://github.com/Illuzzi-code/bcv-api/releases/latest/download/bcv-api-windows-x64.zip)** — paquete completo para Windows x64 (ejecutable, demo, scripts, README y licencia).
- **[bcv-api.exe](https://github.com/Illuzzi-code/bcv-api/releases/latest/download/bcv-api.exe)** — solo el ejecutable.

Descomprime el ZIP, ejecuta `bcv-api.exe` y consulta `http://127.0.0.1:3000/api/tasa/usd`. No necesitas tener Rust instalado.

## Índice

- [Descarga directa (release)](#descarga-directa-release)
- [¿Cómo funciona la API?](#cómo-funciona-la-api)
- [Inicio rápido](#inicio-rápido)
- [Contenido de la carpeta](#contenido-de-la-carpeta)
- [Cómo usar la API desde tu web, app móvil o script](#cómo-usar-la-api-desde-tu-web-app-móvil-o-script)
- [Ejemplos de integración](#ejemplos-de-integración)
- [Referencia de la API](#referencia-de-la-api)
- [Configuración del ejecutable](#configuración-del-ejecutable)
- [Detalles internos del scraping y de la caché](#detalles-internos-del-scraping-y-de-la-caché)
- [Compilar y probar desde el código fuente](#compilar-y-probar-desde-el-código-fuente)
- [Verificación realizada](#verificación-realizada)
- [Solución de problemas](#solución-de-problemas)
- [Notas de seguridad y uso responsable](#notas-de-seguridad-y-uso-responsable)

## ¿Cómo funciona la API?

`bcv-api` es un binario Rust que cumple dos funciones: **scrapea la tasa USD del BCV** y **sirve esa tasa por HTTP** en tu máquina o red local. No usa un navegador headless: el valor ya está en el HTML del BCV, así que lo descarga y lo parsea directamente.

```text
Cliente (web, app móvil, script, curl)
        │  GET http://127.0.0.1:3000/api/tasa/usd
        ▼
┌──────────────────────────────────────────────────────────────┐
│ bcv-api.exe · Axum (HTTP + CORS + logs a stderr)             │
│                                                              │
│  1. ¿Hay una tasa en caché con edad < TTL (300 s)?           │
│       ├─ Sí → responde JSON con "cache": true                │
│       └─ No → toma el mutex y consulta al BCV                │
│                                                              │
│  2. reqwest → GET https://www.bcv.org.ve/                    │
│       └─ scraper → #dolar strong.strong-tb                   │
│            "949,22260000"  (+ fecha valor: 2026-12-28)       │
│                                                              │
│  3. rust_decimal → 949.22260000 → half-up → 949.22           │
│       └─ guarda en caché y responde con "cache": false       │
└──────────────────────────────────────────────────────────────┘
        │
        ▼
JSON: { "ok": true, "moneda": "USD", "tasa": 949.22, ... }
```

### Ciclo de vida de una petición

1. **Entrada HTTP.** Axum recibe `GET /api/tasa/usd` (o su alias `/api/v1/tasa/usd`) y agrega CORS (`Access-Control-Allow-Origin: *`) y `Cache-Control: no-store`.
2. **Revisión de caché.** `AppState` guarda una sola tasa en memoria con su instante de obtención. Si tiene menos de `--ttl` segundos (300 por defecto), responde de inmediato con `"cache": true` sin salir a Internet.
3. **Scraping.** Si la caché está vacía o vencida, se toma un mutex (las peticiones simultáneas esperan y reutilizan el resultado) y se descarga `https://www.bcv.org.ve/` con `reqwest` y un `User-Agent` de navegador.
4. **Extracción.** `scraper` ubica `#dolar strong.strong-tb` (el indicador que dice `USD`; no se confunde con EUR, RUB, CNY ni con las tasas informativas de la banca) y la fecha valor en `div.pull-right span[property="dc:date"]`.
5. **Normalización y redondeo.** El valor `"949,22260000"` se interpreta como decimal venezolano, se redondea a 2 cifras con `MidpointAwayFromZero` (half-up) y se generan `tasa` (`949.22`) y `tasa_texto` (`"949.22"`), conservando `tasa_bcv` (`"949,22260000"`).
6. **Respuesta y caché.** Se guarda la tasa con `"consultado_en"` en UTC, se responde con `"cache": false` y las siguientes peticiones dentro del TTL usan la caché.
7. **Si el BCV falla.** Se hacen 2 intentos (timeout de 20 s y espera de 750 ms entre intentos). Si ambos fallan y hay una tasa en caché de menos de `--stale-max` (24 h por defecto), se devuelve con `"obsoleta": true` y `"advertencia"`; si no hay respaldo, se responde HTTP `502` con el código `bcv_no_disponible`.

### Responsabilidad de cada módulo

| Archivo | Responsabilidad |
| --- | --- |
| `src/main.rs` | Interfaz de línea de comandos (`clap`), arranque del servidor Axum, logs a `stderr`, apagado ordenado con Ctrl+C/SIGTERM y modo `--once`. |
| `src/http.rs` | Router y handlers de `/`, `/health`, `/api/tasa/usd` y `/api/v1/tasa/usd`; CORS, respuestas JSON y errores HTTP. |
| `src/estado.rs` | `AppState`: caché en memoria con `tokio::sync::Mutex`, TTL, reintentos y respaldo de tasa obsoleta si el BCV falla. |
| `src/bcv.rs` | Cliente HTTP contra el BCV, parseo del HTML con `scraper`, normalización numérica y redondeo exacto con `rust_decimal`; define `TasaUsd` y `ErrorBcv`. |
| `src/lib.rs` | Expone los módulos y tipos públicos para las pruebas y para reutilizar la lógica en otro binario Rust. |
| `tests/parser.rs` | Pruebas de extracción, formatos numéricos, redondeo half-up y errores de parseo. |
| `tests/api.rs` | Pruebas HTTP contra un BCV simulado: CORS, caché, alias v1, 404, 502 y respaldo de caché obsoleta. |

## Inicio rápido

```powershell
cd C:\Users\Ericson\bcv-api

# 1) Inicia la API local (déjala corriendo en esta ventana)
.\bcv-api.exe

# 2) En otra terminal, prueba directa contra el ejecutable
.\probar_api.ps1

# 3) Abre la página de ejemplo en tu navegador
start .\ejemplo.html
```

La API queda disponible por defecto en:

```text
http://127.0.0.1:3000/api/tasa/usd
```

Ejemplo de respuesta real (los valores cambian cuando el BCV publica una nueva tasa):

```json
{
  "ok": true,
  "moneda": "USD",
  "fuente": "Banco Central de Venezuela (BCV)",
  "tasa": 949.22,
  "tasa_texto": "949.22",
  "tasa_bcv": "949,22260000",
  "fecha_valor": "2026-12-28",
  "fecha_valor_texto": "Lunes, 28 Diciembre 2026",
  "consultado_en": "2026-12-25T19:56:57Z",
  "url_fuente": "https://www.bcv.org.ve/",
  "cache": false,
  "obsoleta": false,
  "edad_cache_segundos": 0,
  "expira_en_segundos": 300
}
```

`tasa` es el número ya redondeado a 2 decimales (`949.22`). `tasa_bcv` conserva el valor original publicado por el BCV (`949,22260000`) para que puedas auditarlo. `tasa_texto` siempre tiene exactamente 2 decimales (`"949.22"`, `"36.50"`, etc.).

### Salida real de la prueba directa

Esto fue lo que devolvió `.\probar_api.ps1` el 25/12/2026 (segunda consulta, ya servida desde la caché local):

```text
Consultando http://127.0.0.1:3000/api/tasa/usd ...

  Tasa USD del BCV (redondeada a 2 decimales)
  -------------------------------------------
  Moneda:          USD
  Tasa:            Bs. 949,22
  Tasa (texto):    949.22
  Valor BCV crudo: 949,22260000
  Fecha valor:     Lunes, 28 Diciembre 2026 (2026-12-28)
  Consultado:      2026-12-25T19:55:02Z
  Desde cache:     True / Obsoleta: False

  100,00 USD = Bs. 94.922,00

Prueba OK: la API respondio correctamente.
```

También puedes probar directamente sin scripts:

```powershell
curl.exe http://127.0.0.1:3000/api/tasa/usd
curl.exe http://127.0.0.1:3000/health
.\bcv-api.exe --once
```

## Contenido de la carpeta

| Archivo | Descripción |
| --- | --- |
| `bcv-api.exe` | Ejecutable para Windows (copia de `target\release\bcv-api.exe`). No requiere Rust ni dependencias externas. |
| `ejemplo.html` | Demo web autocontenida: muestra la tasa, el valor original del BCV, la fecha valor y convierte montos USD a bolívares. |
| `probar_api.ps1` | Prueba directa con PowerShell: consulta la API, valida el formato de 2 decimales y convierte un monto. |
| `probar_api.py` | La misma prueba directa en Python (solo biblioteca estándar). |
| `bcv-api-windows-x64.zip` | Paquete listo para copiar a otra PC (ejecutable, demo, scripts, README y licencia). |
| `src/` | Código fuente Rust. |
| `tests/` | Pruebas automatizadas del parser y de la API HTTP. |
| `Cargo.toml`, `Cargo.lock` | Manifiesto y versiones bloqueadas de dependencias. |
| `LICENSE` | Licencia MIT del proyecto. |

## Cómo usar la API desde tu web, app móvil o script

Hay dos formas de "apuntar" tu programa al `.exe`:

### Opción A (recomendada): el `.exe` como servidor local

1. Inicia `bcv-api.exe` (déjalo corriendo; puedes crear un acceso directo o una tarea al iniciar Windows).
2. Desde tu web, app o script consume `GET http://127.0.0.1:3000/api/tasa/usd`.
3. La API incluye `Access-Control-Allow-Origin: *` para que puedas llamarla desde el navegador.

Si la API corre en otra máquina o quieres acceder desde un dispositivo móvil en tu red local:

```powershell
.\bcv-api.exe --host 0.0.0.0 --port 3000
```

Luego usa `http://IP-DE-LA-PC:3000/api/tasa/usd` desde el dispositivo (permite el puerto 3000 en el Firewall de Windows si hace falta).

### Opción B: ejecutar el `.exe` en modo one-shot

Si tu programa prefiere lanzar el ejecutable y leer la salida, usa `--once`. Imprime **solo JSON** por `stdout` (los logs van a `stderr`) y termina con código `0` si tuvo éxito o `1` si falló:

```powershell
.\bcv-api.exe --once
```

```powershell
# Desde otro script de PowerShell
$bcv = .\bcv-api.exe --once | ConvertFrom-Json
"La tasa USD es Bs. $($bcv.tasa_texto)"
```

## Ejemplos de integración

### JavaScript para una página web

```javascript
async function obtenerTasaBcv() {
  const respuesta = await fetch("http://127.0.0.1:3000/api/tasa/usd", {
    headers: { Accept: "application/json" },
    cache: "no-store",
  });
  if (!respuesta.ok) throw new Error(`HTTP ${respuesta.status}`);

  const datos = await respuesta.json();
  if (!datos.ok) throw new Error(datos.error?.mensaje ?? "Error de la API");

  console.log(`1 USD = Bs. ${datos.tasa.toFixed(2)}`); // 1 USD = Bs. 949.22
  console.log(`Fecha valor: ${datos.fecha_valor_texto}`);
  return datos.tasa;
}

const tasa = await obtenerTasaBcv();
const montoBs = Math.round(100 * tasa * 100) / 100; // 100 USD en bolívares
```

`ejemplo.html` es una implementación completa de este patrón, con conversor y manejo de errores.

### Python (sin dependencias)

```python
import json
from urllib.request import urlopen

with urlopen("http://127.0.0.1:3000/api/tasa/usd", timeout=60) as respuesta:
    datos = json.load(respuesta)

print(datos["tasa_texto"])                         # 949.22
print(round(100 * datos["tasa"], 2))               # 94922.0
```

También puedes ejecutar la prueba incluida:

```powershell
python .\probar_api.py
python .\probar_api.py --api http://127.0.0.1:3000 --monto 250
```

### PowerShell

```powershell
$tasa = Invoke-RestMethod "http://127.0.0.1:3000/api/tasa/usd"
$tasa.tasa_texto
[Math]::Round(100 * [decimal]$tasa.tasa, 2, [MidpointRounding]::AwayFromZero)
```

O directamente la prueba incluida:

```powershell
.\probar_api.ps1
.\probar_api.ps1 -BaseUrl "http://127.0.0.1:3000" -Monto 250
```

Si PowerShell bloquea la ejecución de scripts por política del sistema:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\probar_api.ps1
```

### App móvil (Flutter / Dart)

```dart
final respuesta = await http.get(Uri.parse('http://10.0.2.2:3000/api/tasa/usd'));
final datos = jsonDecode(respuesta.body) as Map<String, dynamic>;
final tasa = (datos['tasa'] as num).toDouble();
final montoBs = (montoUsd * tasa * 100).round() / 100;
```

Direcciones según el entorno:

| Entorno | URL base |
| --- | --- |
| Misma PC / emulador iOS / web local | `http://127.0.0.1:3000` (o `http://localhost:3000`) |
| Emulador Android | `http://10.0.2.2:3000` |
| Dispositivo físico en la misma red Wi-Fi | `http://IP-LAN-DE-LA-PC:3000` (inicia el `.exe` con `--host 0.0.0.0`) |
| Servidor / VPS / producción | `https://tu-dominio.com` detrás de un proxy inverso con HTTPS |

En Android, si usas HTTP sin TLS durante pruebas locales, recuerda permitir tráfico cleartext en tu configuración de red de desarrollo. En producción publica la API detrás de HTTPS.

> **Nota sobre páginas web publicadas con HTTPS:** los navegadores pueden bloquear que una página `https://` pública llame a `http://127.0.0.1`. Para una web local (incluido abrir `ejemplo.html` desde el disco) funciona sin problema; para una web publicada, expón la API en un servidor con HTTPS o consúmela desde tu backend.

## Referencia de la API

| Método | Ruta | Descripción |
| --- | --- | --- |
| `GET` | `/` | Información del servicio y endpoints disponibles. |
| `GET` | `/health` | Chequeo de vida del servidor. No consulta al BCV. |
| `GET` | `/api/tasa/usd` | Tasa USD del BCV redondeada a 2 decimales. |
| `GET` | `/api/v1/tasa/usd` | Alias versionado del endpoint anterior. |

Todas las respuestas son JSON y llevan `Cache-Control: no-store` en el endpoint de tasa (la caché real la controla el servidor con `--ttl`).

### Campos de la respuesta de tasa

| Campo | Tipo | Descripción |
| --- | --- | --- |
| `ok` | booleano | `true` si la consulta fue exitosa. |
| `moneda` | texto | Siempre `"USD"`. |
| `fuente` | texto | `"Banco Central de Venezuela (BCV)"`. |
| `tasa` | número | Tasa redondeada a 2 decimales (half-up). Úsala para calcular. |
| `tasa_texto` | texto | La misma tasa con exactamente 2 decimales, por ejemplo `"949.22"`. |
| `tasa_bcv` | texto | Valor crudo publicado por el BCV, por ejemplo `"949,22260000"`. |
| `fecha_valor` | texto o `null` | Fecha valor en formato ISO `YYYY-MM-DD`. |
| `fecha_valor_texto` | texto o `null` | Fecha valor tal como la muestra el BCV. |
| `consultado_en` | texto | Momento UTC (ISO 8601) en que se consultó la página del BCV. |
| `url_fuente` | texto | URL desde donde se obtuvo la tasa. |
| `cache` | booleano | `true` si esta respuesta no consultó al BCV sino a la caché local. |
| `obsoleta` | booleano | `true` si la caché superó el TTL y el BCV falló, por lo que se devuelve la última tasa conocida. |
| `edad_cache_segundos` | entero | Edad de la tasa en caché. |
| `expira_en_segundos` | entero | Segundos restantes antes de que la tasa en caché expire. |
| `advertencia` | texto (opcional) | Solo aparece cuando `obsoleta` es `true`; explica el fallo del BCV. |

### Errores

| HTTP | Código | Cuándo ocurre |
| --- | --- | --- |
| `502` | `bcv_no_disponible` | El BCV no respondió tras 2 intentos y no hay una tasa en caché dentro de `--stale-max`. |
| `404` | `ruta_no_encontrada` | La ruta no existe. |

Formato de error:

```json
{
  "ok": false,
  "error": {
    "codigo": "bcv_no_disponible",
    "mensaje": "No se pudo obtener la tasa USD desde el BCV: ..."
  }
}
```

## Configuración del ejecutable

| Opción CLI | Variable de entorno | Valor por defecto | Descripción |
| --- | --- | --- | --- |
| `--host` | `BCV_HOST` | `127.0.0.1` | IP donde escucha la API. Usa `0.0.0.0` para toda la red local. |
| `--port` | `BCV_PORT` | `3000` | Puerto HTTP. |
| `--ttl` | `BCV_CACHE_TTL_SECS` | `300` | Segundos que la tasa se reutiliza desde caché. `0` consulta siempre al BCV. |
| `--stale-max` | `BCV_STALE_MAX_SECS` | `86400` | Antigüedad máxima de una tasa en caché para devolverla si el BCV falla. `0` desactiva el respaldo. |
| `--url` | `BCV_URL` | `https://www.bcv.org.ve/` | Página del BCV a consultar. |
| `--once` | — | desactivado | Consulta una vez, imprime el JSON y termina sin iniciar el servidor. |
| `--help`, `--version` | — | — | Ayuda y versión. |

Ejemplos:

```powershell
.\bcv-api.exe --help
.\bcv-api.exe --port 8080
.\bcv-api.exe --host 0.0.0.0 --port 3000 --ttl 600
.\bcv-api.exe --once
```

En modo servidor se registran las peticiones HTTP y cada actualización de tasa por `stderr`. En modo `--once`, si no defines `RUST_LOG`, solo se emiten advertencias/errores por `stderr`, de modo que `stdout` contiene únicamente el JSON. Para ver más detalle puedes definir `RUST_LOG`, por ejemplo `RUST_LOG=bcv_api=debug,tower_http=info`.

## Detalles internos del scraping y de la caché

1. Se descarga `https://www.bcv.org.ve/` con `reqwest` usando un `User-Agent` de navegador (el sitio puede devolver respuestas incompletas a clientes genéricos como `curl` sin User-Agent).
2. Se parsea el HTML con `scraper`. La tasa se toma de `#dolar strong.strong-tb` y la fecha valor de `div.pull-right span[property="dc:date"]`.
3. El valor con coma decimal venezolana (`949,22260000`) se convierte a `Decimal` exacto y se redondea a 2 decimales con `RoundingStrategy::MidpointAwayFromZero` (half-up). Ejemplos: `949,22260000 → 949.22`, `100,555 → 100.56`.
4. La primera petición consulta al BCV. Las siguientes dentro del TTL (5 minutos por defecto) salen de la caché en memoria (`"cache": true`).
5. Si el BCV falla, se reintenta una vez (espera de 750 ms entre intentos, timeout de 20 s por intento). Si sigue fallando y existe una tasa en caché de menos de 24 h (`--stale-max`), se devuelve con `"obsoleta": true` y `"advertencia"`. Si no hay respaldo, se responde `502`.
6. Las peticiones concurrentes comparten un mutex durante la actualización, así que varias llamadas simultáneas no generan scraping duplicado.
7. El sitio del BCV es la fuente de verdad. Si el BCV cambia su HTML, actualiza los selectores en `src/bcv.rs` y las pruebas en `tests/parser.rs`.

## Compilar y probar desde el código fuente

Requisitos: Rust estable (probado con `rustc 1.100.1` / `cargo 1.100.1` en Windows).

```powershell
cd C:\Users\Ericson\bcv-api
cargo test
cargo build --release
Copy-Item .\target\release\bcv-api.exe .\bcv-api.exe -Force
```

- `cargo test` ejecuta 9 pruebas: 5 del parser/redondeo y 4 de la API HTTP (CORS, caché, alias, 404, 502 y respaldo de caché obsoleta) usando un servidor BCV simulado local.
- `cargo run -- --once` ejecuta el modo one-shot sin compilar release.
- El binario release se compila con `lto = "thin"`, `strip = true` y `panic = "abort"` (ver `Cargo.toml`).

## Verificación realizada

El 25/12/2026 se probó el ejecutable release contra el BCV real en Windows x64 (`rustc 1.100.1`):

- `.\bcv-api.exe --once` → descarga real de `https://www.bcv.org.ve/` OK; `"949,22260000"` se redondeó a `"tasa": 949.22` / `"tasa_texto": "949.22"`, con fecha valor `2026-12-28`.
- `GET /api/tasa/usd` → HTTP `200`, `Content-Type: application/json`, `Access-Control-Allow-Origin: *` y `Cache-Control: no-store`. La segunda llamada devolvió `"cache": true` sin volver a consultar al BCV.
- `GET /api/v1/tasa/usd`, `/health` y `/` → HTTP `200`. Ruta inexistente → HTTP `404` con JSON `ruta_no_encontrada`.
- `OPTIONS /api/tasa/usd` (preflight CORS) → HTTP `200` con `Access-Control-Allow-Origin: *` y `Access-Control-Allow-Methods: GET,HEAD,OPTIONS`.
- `.\probar_api.ps1` y `python .\probar_api.py` → `Prueba OK`; `100,00 USD = Bs. 94.922,00`.
- `cargo test` → 9/9 pruebas aprobadas (5 de parser/redondeo y 4 de la API HTTP).

## Solución de problemas

| Síntoma | Causa probable | Solución |
| --- | --- | --- |
| `No se pudo abrir 127.0.0.1:3000. Puede que el puerto ya este en uso...` | Ya hay otra instancia de `bcv-api.exe` u otro programa usando el puerto 3000. | Usa otro puerto: `.\bcv-api.exe --port 3001` y actualiza la URL en tu cliente o en `ejemplo.html`. |
| `ejemplo.html` muestra "No se pudo conectar con la API..." | El `.exe` no está corriendo, está en otro puerto o la dirección escrita en el campo "Dirección de la API local" no coincide. | Inicia `.\bcv-api.exe`, verifica la URL mostrada en la consola y pulsa "Actualizar tasa". |
| La API responde `502` con código `bcv_no_disponible` | El BCV no respondió tras 2 intentos, no hay Internet/proxy o el BCV cambió su HTML. | Comprueba que `https://www.bcv.org.ve/` abra en el navegador, reintenta y, si el HTML cambió, actualiza los selectores en `src/bcv.rs`. |
| La respuesta trae `"obsoleta": true` | El BCV falló al actualizar, pero existía una tasa en caché de menos de 24 h. | Lee el campo `advertencia`; si necesitas la tasa vigente, reintenta cuando el BCV esté disponible. |
| PowerShell no deja ejecutar `.\probar_api.ps1` | Política de ejecución de scripts. | Ejecuta `powershell -NoProfile -ExecutionPolicy Bypass -File .\probar_api.ps1` o usa `python .\probar_api.py`. |
| La API funciona en la PC pero no desde el móvil | Por defecto solo escucha en `127.0.0.1`. | Inicia con `.\bcv-api.exe --host 0.0.0.0`, usa la IP LAN de la PC y permite el puerto en el Firewall de Windows. |
| Una web publicada en HTTPS no puede llamar a `http://127.0.0.1:3000` | Bloqueo de contenido mixto / acceso a red privada del navegador. | Publica la API detrás de HTTPS en un servidor o consúmela desde el backend de tu web. |
| La tasa no cambia durante unos minutos | Caché local de 5 minutos (`--ttl 300`). | Espera a que expire, inicia con `--ttl 0` para consultar siempre, o ten en cuenta que el propio BCV también cachea su página. |

## Notas de seguridad y uso responsable

- La API no tiene autenticación y permite CORS desde cualquier origen porque es de solo lectura. Si la publicas en Internet, colócala detrás de un proxy inverso con HTTPS y controles de acceso/rate limiting; no expongas el puerto directamente.
- La caché de 5 minutos y el bloqueo durante la actualización evitan golpear repetidamente al BCV. No reduzcas `--ttl` a `0` en un servicio público.
- `bcv-api` no está afiliada al Banco Central de Venezuela. Verifica siempre la tasa en la fuente oficial.
