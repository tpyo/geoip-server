mod writer;

use http_body_util::Full;
use hyper::body::Bytes;
use hyper::server::conn::http1;
use hyper::Error;
use hyper::{service::service_fn, Response};
use hyper::header::CONTENT_TYPE;
use hyper::StatusCode;
use hyper_util::rt::TokioIo;
use maxminddb::Mmap;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::env;
use tokio::net::TcpListener;

use writer::Json;


fn parse_args() -> Result<(SocketAddr, String), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: {} <bind ip:port> <mmdb file>", args[0]);
        std::process::exit(1);
    }

    let bind_host = &args[1];
    let addr = bind_host.to_socket_addrs()?.next().ok_or("Invalid bind host")?;
    let mmdb_file = args[2].clone();

    Ok((addr, mmdb_file))
}

async fn run_server(listener: TcpListener, db: Arc<maxminddb::Reader<Mmap>>) -> Result<(), Box<dyn std::error::Error>> {
    println!("Listening on http://{}", listener.local_addr()?);
    loop {
        let (stream, _) = listener.accept().await?;
        let io = TokioIo::new(stream);
        let db = db.clone();

        tokio::spawn(async move {
            let service = service_fn(move |req| {
                let db = db.clone();
                let path = req.uri().path().trim_start_matches('/').to_string();

                async move {
                    match path.as_str() {
                        "healthz" => {
                            handle_healthcheck().await
                        },
                        _ => {
                            handle_request(&path, db).await
                        }
                    }
                }
            });

            if let Err(err) = http1::Builder::new().serve_connection(io, service).await {
                println!("Error serving connection: {:?}", err);
            }
        });
    }
}

async fn handle_healthcheck() -> Result<Response<Full<Bytes>>, Error> {
    Ok(Response::builder()
    .status(StatusCode::OK)
    .body(Full::new(Bytes::from("{\"status\": \"healthy\"}"))).unwrap())
}

async fn handle_request(path: &str, db: Arc<maxminddb::Reader<Mmap>>) -> Result<Response<Full<Bytes>>, Error> {
    let (status, body) = match path.parse::<IpAddr>() {
        Ok(ipaddr) => match db.lookup(ipaddr).and_then(|result| result.decode::<Json>()) {
            Ok(Some(Json(json))) => (StatusCode::OK, Bytes::from(json)),
            Ok(None) => (StatusCode::NOT_FOUND, Bytes::from("{\"error\": \"not_found\"}")),
            Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, Bytes::from("{\"error\": \"internal_error\"}")),
        },
        Err(_) => (StatusCode::BAD_REQUEST, Bytes::from("{\"error\": \"invalid_ip\"}")),
    };

    Ok::<_, Error>(Response::builder()
    .header(CONTENT_TYPE, "application/json")
    .status(status)
    .body(Full::new(body)).unwrap())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (addr, mmdb_file) = parse_args()?;

    let listener = TcpListener::bind(addr).await?;

    // SAFETY: We assume the mmdb file will not be modified while the server is running.
    // This is a reasonable assumption for production usage where the database file is
    // updated atomically (e.g., by replacing the entire file).
    let db = unsafe { Arc::new(maxminddb::Reader::open_mmap(mmdb_file)?) };

    run_server(listener, db).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tokio_test::assert_ok;

    async fn mock_handle_request(database: &str, ip: &str) -> Result<Response<Full<Bytes>>, Error> {
        let path = format!("MaxMind-DB/test-data/{database}.mmdb");
        // SAFETY: Test database file is read-only and won't be modified during the test.
        let db = unsafe { Arc::new(maxminddb::Reader::open_mmap(path).unwrap()) };
        handle_request(ip, db).await
    }

    /// Looks up an address that has a record and returns the response body.
    async fn lookup(database: &str, ip: &str) -> Bytes {
        let response = mock_handle_request(database, ip).await;
        assert_ok!(&response);
        let mut data = response.unwrap();
        assert_eq!(data.headers().get(CONTENT_TYPE).unwrap(), "application/json");
        assert_eq!(data.status(), StatusCode::OK, "{database} {ip}");
        data.frame().await.unwrap().unwrap().into_data().unwrap()
    }

    #[tokio::test]
    async fn test_handle_request_with_valid_ip() {
        let body = lookup("GeoIP2-City-Test", "89.160.20.128").await;
        let json = serde_json::from_slice::<Value>(&body).unwrap();
        assert_eq!(json["city"]["names"]["en"], "Linköping");
    }

    #[tokio::test]
    async fn test_handle_request_with_ipv6() {
        let body = lookup("GeoIP2-City-Test", "2001:218::1").await;
        let json = serde_json::from_slice::<Value>(&body).unwrap();
        assert_eq!(json["country"]["iso_code"], "JP");
    }

    #[tokio::test]
    async fn test_handle_request_with_each_database_type() {
        // Database, address, JSON pointer into the response, expected value.
        let cases = [
            ("GeoIP-Anonymous-Plus-Test", "1.2.0.1", "/anonymizer_confidence", json!(30)),
            ("GeoIP-Anonymous-Plus-Test", "1.2.0.1", "/provider_name", json!("foo")),
            ("GeoIP-Postals-Test", "214.214.214.219", "/postals/GB", json!(["OX1", "OX2", "OX3"])),
            ("GeoIP-Regions-Test", "214.78.120.1", "/country/iso_code", json!("US")),
            ("GeoIP-Regions-Test", "214.78.120.1", "/subdivisions/0/iso_code", json!("CA")),
            ("GeoIP-Residential-Proxy-Test", "1.2.0.4", "/provider_name", json!("quickshift")),
            ("GeoIP2-Anonymous-IP-Test", "1.124.213.1", "/is_tor_exit_node", json!(true)),
            ("GeoIP2-City-Shield-Test", "89.160.20.128", "/city/names/en", json!("Linköping")),
            ("GeoIP2-City-Test", "89.160.20.128", "/subdivisions/0/iso_code", json!("E")),
            ("GeoIP2-Connection-Type-Test", "1.0.1.1", "/connection_type", json!("Cellular")),
            ("GeoIP2-Country-Shield-Test", "89.160.20.128", "/country/iso_code", json!("SE")),
            ("GeoIP2-Country-Test", "89.160.20.128", "/country/iso_code", json!("SE")),
            ("GeoIP2-DensityIncome-Test", "5.83.124.1", "/average_income", json!(32323)),
            ("GeoIP2-Domain-Test", "1.2.0.1", "/domain", json!("maxmind.com")),
            ("GeoIP2-Enterprise-Shield-Test", "74.209.24.1", "/city/names/en", json!("Chatham")),
            ("GeoIP2-Enterprise-Test", "74.209.24.1", "/city/confidence", json!(11)),
            ("GeoIP2-Enterprise-Test", "74.209.24.1", "/traits/is_legitimate_proxy", json!(true)),
            ("GeoIP2-IP-Risk-Test", "214.2.3.4", "/ip_risk", json!(50.0)),
            ("GeoIP2-ISP-Test", "1.128.0.1", "/autonomous_system_number", json!(1221)),
            ("GeoIP2-ISP-Test", "1.128.0.1", "/isp", json!("Telstra Internet")),
            ("GeoIP2-Static-IP-Score-Test", "1.0.0.1", "/score", json!(0.01)),
            ("GeoIP2-User-Count-Test", "1.2.3.4", "/ipv4_32", json!(3)),
            ("GeoLite2-ASN-Test", "1.0.0.1", "/autonomous_system_organization", json!("Google Inc.")),
            ("GeoLite2-City-Test", "81.2.69.142", "/city/names/en", json!("London")),
            ("GeoLite2-Country-Test", "81.2.69.142", "/country/iso_code", json!("GB")),
        ];

        for (database, ip, pointer, expected) in cases {
            let body = lookup(database, ip).await;
            let json = serde_json::from_slice::<Value>(&body).unwrap();
            assert_eq!(json.pointer(pointer), Some(&expected), "{database} {ip} {pointer}");
        }
    }

    #[tokio::test]
    async fn test_handle_request_with_every_data_type() {
        let body = lookup("MaxMind-DB-test-decoder", "1.1.1.1").await;
        assert_eq!(body, concat!(
            r#"{"array":[1,2,3],"boolean":true,"bytes":[0,0,0,42],"double":42.123456,"float":1.1,"#,
            r#""int32":-268435456,"map":{"mapX":{"arrayX":[7,8,9],"utf8_stringX":"hello"}},"#,
            r#""uint128":1329227995784915872903807060280344576,"uint16":100,"uint32":268435456,"#,
            r#""uint64":1152921504606846976,"utf8_string":"unicode! ☯ - ♫"}"#,
        ));

        // Zero values, including an empty array and an empty map.
        let body = lookup("MaxMind-DB-test-decoder", "0.0.0.0").await;
        assert_eq!(body, concat!(
            r#"{"array":[],"boolean":false,"bytes":[],"double":0.0,"float":0.0,"int32":0,"map":{},"#,
            r#""uint128":0,"uint16":0,"uint32":0,"uint64":0,"utf8_string":""}"#,
        ));
    }

    #[tokio::test]
    async fn test_handle_request_with_hostile_database() {
        // Small files whose records expand to far more data than the file holds.
        // The decoder's limits must stop the response from doing the same.
        let databases = [
            "MaxMind-DB-test-pointer-decoder-dos",
            "MaxMind-DB-test-payload-amplification-dos-worst-case",
        ];

        for database in databases {
            let response = mock_handle_request(database, "1.1.1.1").await;
            assert_ok!(&response);
            assert_eq!(response.unwrap().status(), StatusCode::INTERNAL_SERVER_ERROR, "{database}");
        }
    }

    #[tokio::test]
    async fn test_handle_request_with_unknown_ip() {
        let ip = "192.168.0.1";
        let response = mock_handle_request("GeoIP2-City-Test", ip).await;
        assert_ok!(&response);
        let data = response.unwrap();
        assert_eq!(data.headers().get(CONTENT_TYPE).unwrap(), "application/json");
        assert_eq!(data.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_handle_request_with_invalid_ip() {
        let ip = "invalid-ip";
        let response = mock_handle_request("GeoIP2-City-Test", ip).await;
        assert_ok!(&response);
        let data = response.unwrap();
        assert_eq!(data.status(), StatusCode::BAD_REQUEST);
    }
}