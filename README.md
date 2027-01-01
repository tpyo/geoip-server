# geoip-server
[![Build](https://github.com/tpyo/geoip-server/actions/workflows/build.yml/badge.svg)](https://github.com/tpyo/geoip-server/actions/workflows/build.yml)

Fast, lightweight MaxMind GeoIP lookup server written in Rust

### Starting the server
Usage: `./geoip-server localhost:3000 MaxMind-DB/test-data/GeoIP2-City-Test.mmdb`

### Querying
Make a GET request to http://localhost:3000
```sh
curl http://localhost:3000/89.160.20.128
```

Example response:
```json
{
  "city": {
    "geoname_id": 2694762,
    "names": {
      "de": "Linköping",
      "en": "Linköping",
      "fr": "Linköping",
      "ja": "リンシェーピング",
      "zh-CN": "林雪平"
    }
  },
  "continent": {
    "code": "EU",
    "geoname_id": 6255148,
    "names": {
      "de": "Europa",
      "en": "Europe",
      "es": "Europa",
      "fr": "Europe",
      "ja": "ヨーロッパ",
      "pt-BR": "Europa",
      "ru": "Европа",
      "zh-CN": "欧洲"
    }
  },
  "country": {
    "geoname_id": 2661886,
    "is_in_european_union": true,
    "iso_code": "SE",
    "names": {
      "de": "Schweden",
      "en": "Sweden",
      "es": "Suecia",
      "fr": "Suède",
      "ja": "スウェーデン王国",
      "pt-BR": "Suécia",
      "ru": "Швеция",
      "zh-CN": "瑞典"
    }
  },
  "location": {
    "accuracy_radius": 76,
    "latitude": 58.4167,
    "longitude": 15.6167,
    "time_zone": "Europe/Stockholm"
  },
  "registered_country": {
    "geoname_id": 2921044,
    "is_in_european_union": true,
    "iso_code": "DE",
    "names": {
      "de": "Deutschland",
      "en": "Germany",
      "es": "Alemania",
      "fr": "Allemagne",
      "ja": "ドイツ連邦共和国",
      "pt-BR": "Alemanha",
      "ru": "Германия",
      "zh-CN": "德国"
    }
  },
  "subdivisions": [
    {
      "geoname_id": 2685867,
      "iso_code": "E",
      "names": {
        "en": "Östergötland County",
        "fr": "Comté d'Östergötland"
      }
    }
  ]
}
```

### Supported databases

Tested against the [MaxMind test databases](https://github.com/maxmind/MaxMind-DB/tree/main/test-data):

- GeoIP2 City, Country and Enterprise, including the Shield editions
- GeoLite2 City, Country and ASN
- GeoIP2 Anonymous IP, Connection Type, DensityIncome, Domain, IP Risk, ISP, Static IP Score and User Count
- GeoIP Anonymous Plus, Postals, Regions and Residential Proxy

For example, with `MaxMind-DB/test-data/GeoIP-Anonymous-Plus-Test.mmdb`:

```sh
curl http://localhost:3000/1.2.0.1
```

```json
{
  "anonymizer_confidence": 30,
  "is_anonymous": true,
  "is_anonymous_vpn": true,
  "network_last_seen": "2025-04-14",
  "provider_name": "foo"
}
```

### Health check

`GET /healthz` returns `200 OK` once the database is loaded and the server is accepting connections, which makes it suitable for liveness and readiness probes.

```sh
curl http://localhost:3000/healthz
```

```json
{"status": "healthy"}
```

### Docker usage

Multi-arch (amd64/arm64) images are published to
[GHCR](https://github.com/tpyo/geoip-server/pkgs/container/geoip-server):

```sh
docker pull ghcr.io/tpyo/geoip-server:latest
```

The image contains only the `/geoip-server` binary. It does not include a database.

#### Mount the database

```sh
docker run --rm -p 3000:3000 -v /path/to/GeoIP2-City.mmdb:/GeoIP2-City.mmdb:ro \
  ghcr.io/tpyo/geoip-server:latest /geoip-server 0.0.0.0:3000 /GeoIP2-City.mmdb
```

#### Bake the database into your own image

Use the published image as a build stage and copy the binary into an image alongside your MMDB file:

```dockerfile
FROM ghcr.io/tpyo/geoip-server:latest AS server

FROM scratch
COPY --from=server /geoip-server /geoip-server
COPY GeoIP2-City.mmdb /GeoIP2-City.mmdb
EXPOSE 3000
CMD ["/geoip-server", "0.0.0.0:3000", "/GeoIP2-City.mmdb"]
```

```sh
docker build -t my-geoip-server .
docker run --rm -p 3000:3000 my-geoip-server
```
