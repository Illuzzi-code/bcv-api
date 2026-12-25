use bcv_api::{ErrorBcv, TasaUsd, URL_BCV};

fn html_con_valor(valor: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="es">
<head><meta charset="utf-8"><title>Banco Central de Venezuela |</title></head>
<body>
  <div id="euro"><strong class="strong-tb">1.000,00000000</strong></div>
  <div id="dolar" class="col-sm-12 col-xs-12 ">
    <div class="field-content">
      <div class="row recuadrotsmc">
        <div class="col-sm-6 col-xs-6">
          <span style="display: inline; margin-left: 15px;"> USD</span>
        </div>
        <div class="col-sm-6 col-xs-6 centrado textp">
          <strong class="strong-tb">{valor}</strong>
        </div>
      </div>
    </div>
  </div>
  <div class="pull-right dinpro center">
    Fecha Valor: <span property="dc:date" datatype="xsd:dateTime" content="2026-12-28T00:00:00-04:00" class="date-display-single">Lunes, 28 Diciembre  2026</span>
    <hr>
  </div>
  <span property="dc:date" content="2026-11-01T00:00:00-04:00">Noviembre - 2026</span>
</body>
</html>"#
    )
}

#[test]
fn parsea_la_tasa_usd_real_y_la_redondea_a_dos_decimales() {
    let tasa = TasaUsd::desde_html(&html_con_valor("949,22260000"), URL_BCV).unwrap();

    assert_eq!(tasa.moneda, "USD");
    assert!(tasa.fuente.contains("Banco Central de Venezuela"));
    assert_eq!(tasa.tasa, 949.22);
    assert_eq!(tasa.tasa_texto, "949.22");
    assert_eq!(tasa.tasa_bcv, "949,22260000");
    assert_eq!(tasa.fecha_valor.as_deref(), Some("2026-12-28"));
    assert_eq!(
        tasa.fecha_valor_texto.as_deref(),
        Some("Lunes, 28 Diciembre 2026")
    );
    assert_eq!(tasa.url_fuente, URL_BCV);
    assert!(chrono::DateTime::parse_from_rfc3339(&tasa.consultado_en).is_ok());
}

#[test]
fn redondea_half_up_a_dos_decimales() {
    let casos = [
        ("949,22260000", "949.22", 949.22),
        ("100,555", "100.56", 100.56),
        ("100,554999", "100.55", 100.55),
        ("100,005", "100.01", 100.01),
        ("949,2", "949.20", 949.2),
        ("1234", "1234.00", 1234.0),
        ("1.234,567", "1234.57", 1234.57),
        ("1,234.567", "1234.57", 1234.57),
        ("1.234.567,89", "1234567.89", 1234567.89),
        ("1,234,567.894", "1234567.89", 1234567.89),
    ];

    for (entrada, texto_esperado, numero_esperado) in casos {
        let tasa = TasaUsd::desde_html(&html_con_valor(entrada), URL_BCV)
            .unwrap_or_else(|error| panic!("falló con '{entrada}': {error}"));
        assert_eq!(tasa.tasa_texto, texto_esperado, "entrada: {entrada}");
        assert_eq!(tasa.tasa, numero_esperado, "entrada: {entrada}");
    }
}

#[test]
fn funciona_sin_fecha_valor() {
    let html = r#"<html><body><div id="dolar"><span>USD</span><strong class="strong-tb">36,50</strong></div></body></html>"#;
    let tasa = TasaUsd::desde_html(html, URL_BCV).unwrap();

    assert_eq!(tasa.tasa, 36.5);
    assert_eq!(tasa.tasa_texto, "36.50");
    assert_eq!(tasa.fecha_valor, None);
    assert_eq!(tasa.fecha_valor_texto, None);
}

#[test]
fn rechaza_paginas_sin_el_bloque_dolar() {
    let html =
        r#"<html><body><div id="euro"><strong class="strong-tb">1,00</strong></div></body></html>"#;
    let error = TasaUsd::desde_html(html, URL_BCV).unwrap_err();

    assert!(matches!(error, ErrorBcv::BloqueDolarNoEncontrado));
}

#[test]
fn rechaza_valores_invalidos_cero_o_negativos() {
    for valor in ["N/D", "", "0,00", "-5,00", "abc"] {
        let error = TasaUsd::desde_html(&html_con_valor(valor), URL_BCV).unwrap_err();
        assert!(
            matches!(
                error,
                ErrorBcv::TasaNoEncontrada | ErrorBcv::TasaInvalida(_)
            ),
            "valor: '{valor}', error: {error:?}"
        );
    }
}
