#!/usr/bin/env python3
"""Prueba directa de la API local bcv-api (solo usa la biblioteca estandar)."""

import argparse
import json
import re
import sys
from decimal import Decimal, ROUND_HALF_UP
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


def main() -> int:
    parser = argparse.ArgumentParser(description="Prueba la API local de la tasa USD del BCV")
    parser.add_argument("--api", default="http://127.0.0.1:3000", help="URL base de la API")
    parser.add_argument("--monto", default="100", help="Monto en USD para convertir")
    args = parser.parse_args()

    url = f"{args.api.rstrip('/')}/api/tasa/usd"
    print(f"Consultando {url} ...")
    try:
        peticion = Request(url, headers={"Accept": "application/json"})
        with urlopen(peticion, timeout=60) as respuesta:
            datos = json.load(respuesta)
    except HTTPError as error:
        detalle = error.read().decode("utf-8", "replace")
        print(f"ERROR HTTP {error.code}: {detalle}", file=sys.stderr)
        return 1
    except (URLError, TimeoutError, OSError) as error:
        print(f"ERROR: no se pudo conectar con {url}: {error}", file=sys.stderr)
        print("Inicia el servidor en otra terminal con: .\\bcv-api.exe", file=sys.stderr)
        return 1

    if not datos.get("ok"):
        print(f"ERROR: la API respondio con error: {datos}", file=sys.stderr)
        return 1

    tasa = Decimal(str(datos["tasa"]))
    monto = Decimal(args.monto)
    equivalente = (monto * tasa).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

    print()
    print("  Tasa USD del BCV (redondeada a 2 decimales)")
    print("  -------------------------------------------")
    print(f"  Moneda:          {datos.get('moneda')}")
    print(f"  Tasa:            Bs. {tasa:.2f}")
    print(f"  Tasa (texto):    {datos.get('tasa_texto')}")
    print(f"  Valor BCV crudo: {datos.get('tasa_bcv')}")
    print(f"  Fecha valor:     {datos.get('fecha_valor_texto')} ({datos.get('fecha_valor')})")
    print(f"  Consultado:      {datos.get('consultado_en')}")
    print(f"  Desde cache:     {datos.get('cache')} / Obsoleta: {datos.get('obsoleta')}")
    if datos.get("advertencia"):
        print(f"  Advertencia:     {datos['advertencia']}")
    print()
    print(f"  {monto:.2f} USD = Bs. {equivalente:.2f}")
    print()

    errores = []
    if datos.get("moneda") != "USD":
        errores.append("la moneda recibida no es USD")
    if not re.fullmatch(r"\d+\.\d{2}", str(datos.get("tasa_texto", ""))):
        errores.append("tasa_texto no tiene exactamente 2 decimales")
    if tasa != tasa.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP):
        errores.append("la tasa no esta redondeada a 2 decimales")
    if errores:
        for error in errores:
            print(f"ERROR: {error}.", file=sys.stderr)
        return 1

    print("Prueba OK: la API respondio correctamente.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
