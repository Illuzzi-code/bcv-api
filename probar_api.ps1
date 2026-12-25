param(
    [string]$BaseUrl = "http://127.0.0.1:3000",
    [decimal]$Monto = 100
)

$ErrorActionPreference = "Stop"
$BaseUrl = $BaseUrl.TrimEnd("/")
$url = "$BaseUrl/api/tasa/usd"

Write-Host "Consultando $url ..." -ForegroundColor Cyan
try {
    $respuesta = Invoke-RestMethod -Uri $url -Method Get -TimeoutSec 60 -Headers @{ Accept = "application/json" }
} catch {
    Write-Host "ERROR: no se pudo conectar con la API en $BaseUrl." -ForegroundColor Red
    Write-Host "Inicia el servidor en otra terminal con: .\bcv-api.exe" -ForegroundColor Yellow
    Write-Host "Detalle: $($_.Exception.Message)" -ForegroundColor DarkGray
    exit 1
}

if (-not $respuesta.ok -or $null -eq $respuesta.tasa) {
    Write-Host "ERROR: la API respondio sin una tasa valida." -ForegroundColor Red
    exit 1
}

$cultura = [System.Globalization.CultureInfo]::GetCultureInfo("es-VE")
$tasa = [decimal]$respuesta.tasa
$equivalente = [Math]::Round($Monto * $tasa, 2, [MidpointRounding]::AwayFromZero)

Write-Host ""
Write-Host "  Tasa USD del BCV (redondeada a 2 decimales)" -ForegroundColor Green
Write-Host "  -------------------------------------------"
Write-Host ("  Moneda:          {0}" -f $respuesta.moneda)
Write-Host ("  Tasa:            Bs. {0}" -f $tasa.ToString("N2", $cultura))
Write-Host ("  Tasa (texto):    {0}" -f $respuesta.tasa_texto)
Write-Host ("  Valor BCV crudo: {0}" -f $respuesta.tasa_bcv)
Write-Host ("  Fecha valor:     {0} ({1})" -f $respuesta.fecha_valor_texto, $respuesta.fecha_valor)
Write-Host ("  Consultado:      {0}" -f $respuesta.consultado_en)
Write-Host ("  Desde cache:     {0} / Obsoleta: {1}" -f $respuesta.cache, $respuesta.obsoleta)
if ($respuesta.advertencia) {
    Write-Host ("  Advertencia:     {0}" -f $respuesta.advertencia) -ForegroundColor Yellow
}
Write-Host ""
Write-Host ("  {0} USD = Bs. {1}" -f $Monto.ToString("N2", $cultura), $equivalente.ToString("N2", $cultura)) -ForegroundColor Cyan
Write-Host ""

if ($respuesta.moneda -ne "USD") {
    Write-Host "ERROR: la moneda recibida no es USD." -ForegroundColor Red
    exit 1
}
if ($respuesta.tasa_texto -notmatch '^\d+\.\d{2}$') {
    Write-Host "ERROR: tasa_texto no tiene exactamente 2 decimales." -ForegroundColor Red
    exit 1
}
if ($tasa -ne [Math]::Round($tasa, 2, [MidpointRounding]::AwayFromZero)) {
    Write-Host "ERROR: la tasa no esta redondeada a 2 decimales." -ForegroundColor Red
    exit 1
}

Write-Host "Prueba OK: la API respondio correctamente." -ForegroundColor Green
