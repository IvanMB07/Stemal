//! Cliente HTTP mínimo hacia el `llama-server` local (127.0.0.1).
//!
//! `ureq` 3 sin características por defecto: sin TLS, sin compresión, sin
//! JSON propio (el JSON lo gestiona `serde_json`). Es síncrono, sin runtime.

use serde_json::{json, Value};
use std::time::{Duration, Instant};
use stemal_core::InferencerError;

/// Tamaño máximo que se lee de cualquier respuesta.
const MAX_BODY: u64 = 1024 * 1024;
const MAX_HEALTH_BODY: u64 = 64 * 1024;
/// En bucle local la conexión se establece (o se rechaza) al instante. En
/// Windows, sin embargo, conectar a un puerto cerrado no falla de inmediato
/// (reintenta unos 2 s): sin este plazo ese caso se clasificaba como `Timeout`.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
/// Plazo máximo de cada consulta de `/health` y de la comprobación de identidad.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub port: u16,
    pub api_key: String,
}

/// Fallo de una petición, con más detalle del que cabe en `InferencerError`
/// (el cliente del sidecar decide con él si relanza el servidor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nadie escucha (o no se conectó a tiempo): el servidor no está.
    NoConnection,
    /// 503: el servidor está vivo pero cargando u ocupado.
    Busy,
    Timeout,
    Http(u16),
    /// Error de E/S a mitad de la petición (la conexión se cortó).
    Io,
    Invalid,
}

impl From<Failure> for InferencerError {
    fn from(f: Failure) -> Self {
        match f {
            Failure::NoConnection | Failure::Busy => InferencerError::Unavailable,
            Failure::Timeout => InferencerError::Timeout,
            Failure::Http(s) => InferencerError::Other(format!("http status {s}")),
            Failure::Io => InferencerError::Other("http: io".into()),
            Failure::Invalid => InferencerError::InvalidResponse,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Health {
    Ready,
    /// 503: el modelo aún se está cargando.
    Loading,
    /// 401/403/404, cuerpo inesperado u otro estado: no es nuestro servidor (o está roto).
    Fatal(u16),
    NoConnection,
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(CONNECT_TIMEOUT.min(timeout)))
        // Los 4xx/5xx se tratan a mano (503 = modelo aún cargando).
        .http_status_as_error(false)
        // Nunca proxies ni redirecciones: solo bucle local.
        .proxy(None)
        .max_redirects(0)
        .build()
        .into()
}

/// Cuerpo de la petición de `/v1/chat/completions` con muestreo determinista
/// explícito (no se confía en los valores por defecto del servidor).
///
/// `enable_thinking=false` desactiva el razonamiento de Gemma 4: medido con
/// `llama-server` b13710, sin él genera 509 tokens ocultos para una frase de
/// 15 palabras (5,25 s); con él, 17 tokens y 461 ms.
pub fn request_body(system: &str, user: &str, max_tokens: usize) -> Value {
    json!({
        "model": "stemal",
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        "temperature": 0.0,
        "top_p": 1.0,
        "repeat_penalty": 1.0,
        "max_tokens": max_tokens,
        "stream": false,
        "chat_template_kwargs": {"enable_thinking": false},
        // El prompt del sistema (~900 tokens) es idéntico en cada llamada.
        "cache_prompt": true,
    })
}

/// `finish_reason` de la respuesta, solo para el diagnóstico (es un metadato del servidor).
pub fn finish_reason_of(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let r = v.get("choices")?.get(0)?.get("finish_reason")?.as_str()?;
    Some(r.chars().take(24).collect())
}

/// Extrae el texto de la respuesta. Solo se acepta `finish_reason == "stop"`
/// (una respuesta truncada, de herramientas, etc. no es una corrección) y
/// contenido no vacío.
pub fn parse_completion(body: &str) -> Result<String, InferencerError> {
    let value: Value = serde_json::from_str(body).map_err(|_| InferencerError::InvalidResponse)?;
    let choice = value
        .get("choices")
        .and_then(|c| c.get(0))
        .ok_or(InferencerError::InvalidResponse)?;
    if choice.get("finish_reason").and_then(Value::as_str) != Some("stop") {
        return Err(InferencerError::InvalidResponse);
    }
    let content = choice
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .ok_or(InferencerError::InvalidResponse)?;
    if content.is_empty() {
        return Err(InferencerError::InvalidResponse);
    }
    Ok(content.to_owned())
}

fn map_error(e: ureq::Error) -> Failure {
    match e {
        // Fases previas al envío: el servidor no está (en Windows un puerto
        // cerrado agota el plazo de conexión en vez de rechazarla).
        ureq::Error::Timeout(ureq::Timeout::Connect | ureq::Timeout::Resolve) => {
            Failure::NoConnection
        }
        ureq::Error::Timeout(_) => Failure::Timeout,
        ureq::Error::ConnectionFailed => Failure::NoConnection,
        ureq::Error::Io(io) => match io.kind() {
            std::io::ErrorKind::ConnectionRefused => Failure::NoConnection,
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => Failure::Timeout,
            _ => Failure::Io,
        },
        ureq::Error::BodyExceedsLimit(_) => Failure::Invalid,
        _ => Failure::Io,
    }
}

/// Lee el cuerpo con límite explícito y solo se llama tras mirar el estado.
fn read_body(
    response: &mut ureq::http::Response<ureq::Body>,
    limit: u64,
) -> Result<String, Failure> {
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(map_error)
}

impl Endpoint {
    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{}", self.port, path)
    }

    pub fn complete_raw(
        &self,
        system: &str,
        user: &str,
        max_tokens: usize,
        timeout: Duration,
    ) -> Result<String, Failure> {
        let body = request_body(system, user, max_tokens).to_string();
        let mut response = agent(timeout)
            .post(&self.url("/v1/chat/completions"))
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(map_error)?;
        match response.status().as_u16() {
            200 => {
                let text = read_body(&mut response, MAX_BODY)?;
                match parse_completion(&text) {
                    Ok(content) => Ok(content),
                    Err(_) => {
                        // Metadato del servidor, nunca texto del usuario.
                        crate::diagnostics::log_event(
                            "HTTP_BAD_COMPLETION",
                            Some(&format!(
                                "finish_reason={}",
                                finish_reason_of(&text).as_deref().unwrap_or("?")
                            )),
                        );
                        Err(Failure::Invalid)
                    }
                }
            }
            503 => Err(Failure::Busy),
            s => Err(Failure::Http(s)),
        }
    }

    /// Consulta de `/health` acotada a `timeout`. El cuerpo se lee solo con 200.
    pub fn health(&self, timeout: Duration) -> Health {
        let mut response = match agent(timeout)
            .get(&self.url("/health"))
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .call()
        {
            Ok(r) => r,
            // Un fallo de red o un plazo agotado se reintentan hasta el límite global.
            Err(_) => return Health::NoConnection,
        };
        match response.status().as_u16() {
            200 => {
                let ok = read_body(&mut response, MAX_HEALTH_BODY)
                    .ok()
                    .and_then(|b| serde_json::from_str::<Value>(&b).ok())
                    .and_then(|v| v.get("status").and_then(Value::as_str).map(|s| s == "ok"))
                    .unwrap_or(false);
                if ok {
                    Health::Ready
                } else {
                    Health::Fatal(200)
                }
            }
            503 => Health::Loading,
            s => Health::Fatal(s),
        }
    }

    /// Comprueba que quien responde en el puerto es **nuestro** servidor:
    /// solo él conoce la clave, así que una clave errónea debe dar 401. Si
    /// otro proceso ganó la carrera del puerto efímero (y no exige clave),
    /// respondería otra cosa y no se le envía el texto seleccionado. La
    /// petición no lleva texto del usuario. [No verificado] que `b13710`
    /// devuelva 401 aquí antes de validar el cuerpo.
    pub fn verify_identity(&self, timeout: Duration) -> bool {
        let wrong = format!("{}-no", self.api_key);
        match agent(timeout)
            .post(&self.url("/v1/chat/completions"))
            .header("Authorization", &format!("Bearer {wrong}"))
            .header("Content-Type", "application/json")
            .send("{}")
        {
            Ok(r) => r.status().as_u16() == 401,
            Err(_) => false,
        }
    }
}

/// Espera a que el servidor esté listo y sea el nuestro. `alive` permite
/// abortar enseguida si el proceso hijo ha muerto; se consulta antes **y
/// después** de cada sondeo. Un error fatal (401/404/cuerpo inesperado) es
/// `Unavailable` inmediato (reintentable con un servidor nuevo); el plazo
/// global se respeta también en cada sondeo y en cada pausa.
pub fn wait_ready(
    endpoint: &Endpoint,
    timeout: Duration,
    alive: &mut dyn FnMut() -> bool,
) -> Result<(), InferencerError> {
    let start = Instant::now();
    let remaining = || timeout.saturating_sub(start.elapsed());
    let mut delay = Duration::from_millis(50);
    loop {
        if !alive() {
            return Err(InferencerError::Unavailable);
        }
        let left = remaining();
        if left.is_zero() {
            return Err(InferencerError::Timeout);
        }
        let health = endpoint.health(PROBE_TIMEOUT.min(left));
        if !alive() {
            // El hijo murió (p. ej. no pudo abrir el puerto): lo que respondió
            // no era él.
            return Err(InferencerError::Unavailable);
        }
        match health {
            Health::Ready => {
                let left = remaining().max(Duration::from_millis(200));
                return if endpoint.verify_identity(PROBE_TIMEOUT.min(left)) {
                    Ok(())
                } else {
                    Err(InferencerError::Unavailable)
                };
            }
            Health::Fatal(_) => return Err(InferencerError::Unavailable),
            Health::Loading | Health::NoConnection => {}
        }
        let left = remaining();
        if left.is_zero() {
            return Err(InferencerError::Timeout);
        }
        std::thread::sleep(delay.min(left));
        delay = (delay * 2).min(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Servidor de pruebas: atiende `responses.len()` conexiones en orden y
    /// devuelve las peticiones recibidas.
    fn mock(responses: Vec<String>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for resp in responses {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = vec![0u8; 16384];
                let mut n = 0;
                loop {
                    let k = s.read(&mut buf[n..]).unwrap();
                    n += k;
                    let head = String::from_utf8_lossy(&buf[..n]).to_string();
                    if let Some(pos) = head.find("\r\n\r\n") {
                        let len = head[..pos]
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if n >= pos + 4 + len {
                            break;
                        }
                    }
                    if k == 0 {
                        break;
                    }
                }
                seen.push(String::from_utf8_lossy(&buf[..n]).to_string());
                s.write_all(resp.as_bytes()).unwrap();
            }
            seen
        });
        (port, handle)
    }

    fn http(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }
    const OK_HEALTH: &str = "{\"status\":\"ok\"}";

    fn ep(port: u16) -> Endpoint {
        Endpoint {
            port,
            api_key: "k3y".into(),
        }
    }

    fn closed_port() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    }

    fn complete(ep: &Endpoint) -> Result<String, InferencerError> {
        ep.complete_raw("s", "u", 5, Duration::from_secs(5))
            .map_err(Into::into)
    }

    #[test]
    fn body_has_explicit_deterministic_sampling_and_thinking_disabled() {
        let b = request_body("S", "U", 77);
        assert_eq!(b["temperature"], 0.0);
        assert_eq!(b["top_p"], 1.0);
        assert_eq!(b["repeat_penalty"], 1.0);
        assert_eq!(b["max_tokens"], 77);
        assert_eq!(b["stream"], false);
        assert_eq!(b["cache_prompt"], true);
        assert_eq!(b["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["messages"][1]["content"], "U");
        // Tal cual viaja por el cable: `false` booleano, no la cadena "false".
        assert!(b
            .to_string()
            .contains("\"chat_template_kwargs\":{\"enable_thinking\":false}"));
    }

    #[test]
    fn parse_completion_cases() {
        let ok = r#"{"choices":[{"message":{"content":"Hola"},"finish_reason":"stop"}]}"#;
        assert_eq!(parse_completion(ok).unwrap(), "Hola");
        for bad in [
            r#"{"choices":[{"message":{"content":"Ho"},"finish_reason":"length"}]}"#,
            r#"{"choices":[{"message":{"content":"x"},"finish_reason":"tool_calls"}]}"#,
            r#"{"choices":[{"message":{"content":"x"},"finish_reason":null}]}"#,
            r#"{"choices":[{"message":{"content":"x"}}]}"#,
            r#"{"choices":[{"message":{"content":""},"finish_reason":"stop"}]}"#,
            r#"{"choices":[{"message":{"content":null},"finish_reason":"stop"}]}"#,
            r#"{"choices":[{"message":{},"finish_reason":"stop"}]}"#,
            r#"{"choices":[]}"#,
            "no json",
        ] {
            assert_eq!(
                parse_completion(bad),
                Err(InferencerError::InvalidResponse),
                "{bad}"
            );
        }
        assert_eq!(
            finish_reason_of(r#"{"choices":[{"finish_reason":"length"}]}"#).as_deref(),
            Some("length")
        );
    }

    #[test]
    fn complete_sends_auth_and_returns_content() {
        let body = r#"{"choices":[{"message":{"content":"Salida ñ"},"finish_reason":"stop"}]}"#;
        let (port, h) = mock(vec![http("200 OK", body)]);
        assert_eq!(complete(&ep(port)).unwrap(), "Salida ñ");
        let req = h.join().unwrap().remove(0);
        assert!(req.starts_with("POST /v1/chat/completions"));
        assert!(req.to_lowercase().contains("authorization: bearer k3y"));
        assert!(req.contains("\"temperature\":0.0"));
        assert!(req.contains("\"enable_thinking\":false"));
    }

    #[test]
    fn status_mapping_distinguishes_busy_from_other_errors() {
        let (port, h) = mock(vec![http("503 Service Unavailable", "{}")]);
        assert_eq!(
            ep(port).complete_raw("s", "u", 5, Duration::from_secs(5)),
            Err(Failure::Busy)
        );
        h.join().unwrap();
        let (port, h) = mock(vec![http("401 Unauthorized", "{}")]);
        assert_eq!(
            ep(port).complete_raw("s", "u", 5, Duration::from_secs(5)),
            Err(Failure::Http(401))
        );
        h.join().unwrap();
        assert_eq!(
            InferencerError::from(Failure::Busy),
            InferencerError::Unavailable
        );
    }

    #[test]
    fn connection_refused_is_unavailable() {
        assert_eq!(
            complete(&ep(closed_port())),
            Err(InferencerError::Unavailable)
        );
    }

    #[test]
    fn windows_style_connect_timeout_is_classified_as_no_connection_not_timeout() {
        // En Windows un puerto cerrado agota el plazo de conexión en lugar de
        // rechazarla; el plazo de lectura de una petición en curso sigue siendo Timeout.
        assert_eq!(
            map_error(ureq::Error::Timeout(ureq::Timeout::Connect)),
            Failure::NoConnection
        );
        assert_eq!(
            map_error(ureq::Error::Timeout(ureq::Timeout::Resolve)),
            Failure::NoConnection
        );
        assert_eq!(
            map_error(ureq::Error::Timeout(ureq::Timeout::Global)),
            Failure::Timeout
        );
        assert_eq!(
            map_error(ureq::Error::Timeout(ureq::Timeout::RecvResponse)),
            Failure::Timeout
        );
        let io = |k| ureq::Error::Io(std::io::Error::from(k));
        assert_eq!(
            map_error(io(std::io::ErrorKind::ConnectionRefused)),
            Failure::NoConnection
        );
        assert_eq!(
            map_error(io(std::io::ErrorKind::TimedOut)),
            Failure::Timeout
        );
        assert_eq!(
            map_error(io(std::io::ErrorKind::ConnectionReset)),
            Failure::Io
        );
        assert_eq!(map_error(io(std::io::ErrorKind::BrokenPipe)), Failure::Io);
        assert_eq!(
            map_error(ureq::Error::ConnectionFailed),
            Failure::NoConnection
        );
    }

    #[test]
    fn mid_request_io_errors_are_not_mapped_to_unavailable() {
        // Un corte a mitad de la petición no debe disparar una repetición
        // automática de la inferencia entera.
        assert!(matches!(
            InferencerError::from(Failure::Io),
            InferencerError::Other(_)
        ));
    }

    #[test]
    fn slow_server_times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            drop(s);
        });
        let r = ep(port).complete_raw("s", "u", 5, Duration::from_millis(300));
        assert_eq!(r, Err(Failure::Timeout));
        h.join().unwrap();
    }

    #[test]
    fn oversized_response_is_rejected_by_the_body_limit() {
        let huge = "x".repeat((MAX_BODY + 10) as usize);
        let (port, h) = mock(vec![http("200 OK", &huge)]);
        assert_eq!(
            ep(port).complete_raw("s", "u", 5, Duration::from_secs(10)),
            Err(Failure::Invalid)
        );
        h.join().unwrap();
    }

    #[test]
    fn health_classification() {
        let cases = [
            (http("200 OK", OK_HEALTH), Health::Ready),
            (
                http("200 OK", "{\"status\":\"loading\"}"),
                Health::Fatal(200),
            ),
            (http("200 OK", "<html>otra cosa</html>"), Health::Fatal(200)),
            (
                http("503 Service Unavailable", "{\"error\":\"loading\"}"),
                Health::Loading,
            ),
            (http("401 Unauthorized", "{}"), Health::Fatal(401)),
            (http("404 Not Found", "{}"), Health::Fatal(404)),
            (http("500 Internal Server Error", "{}"), Health::Fatal(500)),
        ];
        for (response, expected) in cases {
            let (port, h) = mock(vec![response]);
            assert_eq!(ep(port).health(Duration::from_secs(2)), expected);
            h.join().unwrap();
        }
        assert_eq!(
            ep(closed_port()).health(Duration::from_secs(2)),
            Health::NoConnection
        );
    }

    #[test]
    fn identity_requires_401_for_a_wrong_key() {
        let (port, h) = mock(vec![http("401 Unauthorized", "{}")]);
        assert!(ep(port).verify_identity(Duration::from_secs(2)));
        let req = h.join().unwrap().remove(0);
        assert!(req.contains("Bearer k3y-no"), "se envía una clave errónea");
        assert!(!req.contains("Bearer k3y\r\n"), "nunca la clave real");
        let (port, h) = mock(vec![http("400 Bad Request", "{}")]);
        assert!(!ep(port).verify_identity(Duration::from_secs(2)));
        h.join().unwrap();
    }

    #[test]
    fn wait_ready_polls_through_loading_then_verifies_identity() {
        let (port, h) = mock(vec![
            http("503 Service Unavailable", "{\"error\":\"loading\"}"),
            http("200 OK", OK_HEALTH),
            http("401 Unauthorized", "{}"),
        ]);
        wait_ready(&ep(port), Duration::from_secs(10), &mut || true).unwrap();
        h.join().unwrap();
    }

    #[test]
    fn port_taken_by_a_foreign_process_is_never_trusted() {
        // Un proceso ajeno responde 200 a /health, pero nuestro hijo (que no
        // pudo abrir el puerto) ha muerto: `alive()` es falso tras el sondeo.
        let (port, h) = mock(vec![http("200 OK", OK_HEALTH)]);
        let mut calls = 0;
        let mut alive = || {
            calls += 1;
            calls == 1 // vivo antes del sondeo, muerto después
        };
        assert_eq!(
            wait_ready(&ep(port), Duration::from_secs(10), &mut alive),
            Err(InferencerError::Unavailable)
        );
        h.join().unwrap();
    }

    #[test]
    fn foreign_server_that_does_not_enforce_our_key_is_rejected_even_if_child_is_alive() {
        // El hijo sigue vivo (aún arrancando) pero el puerto lo contesta un
        // servidor ajeno sin clave: /health 200 y 400 a la sonda de identidad.
        let (port, h) = mock(vec![
            http("200 OK", OK_HEALTH),
            http("400 Bad Request", "{}"),
        ]);
        assert_eq!(
            wait_ready(&ep(port), Duration::from_secs(10), &mut || true),
            Err(InferencerError::Unavailable)
        );
        let seen = h.join().unwrap();
        assert!(
            !seen
                .iter()
                .any(|r| r.contains("Bearer k3y\r\n") && r.starts_with("POST")),
            "no se envía la clave real ni texto a un servidor sin verificar"
        );
    }

    #[test]
    fn health_401_or_404_fail_immediately_without_retrying_until_the_deadline() {
        for status in ["401 Unauthorized", "404 Not Found"] {
            let (port, h) = mock(vec![http(status, "{}")]);
            let start = Instant::now();
            assert_eq!(
                wait_ready(&ep(port), Duration::from_secs(180), &mut || true),
                Err(InferencerError::Unavailable),
                "{status}"
            );
            assert!(start.elapsed() < Duration::from_secs(5));
            assert_eq!(
                h.join().unwrap().len(),
                1,
                "una sola petición: no se reintenta"
            );
        }
    }

    #[test]
    fn wait_ready_aborts_when_child_dies_and_respects_the_deadline() {
        let port = closed_port();
        assert_eq!(
            wait_ready(&ep(port), Duration::from_secs(10), &mut || false),
            Err(InferencerError::Unavailable)
        );
        let start = Instant::now();
        assert_eq!(
            wait_ready(&ep(port), Duration::from_millis(300), &mut || true),
            Err(InferencerError::Timeout)
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "plazo global respetado: {:?}",
            start.elapsed()
        );
    }
}
