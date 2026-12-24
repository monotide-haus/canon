# canon's copy of tiny_http 0.12.0

canon's server is built on this copy of [tiny_http](https://github.com/tiny-http/tiny-http) 0.12.0 as published on crates.io, under its own licence (MIT or Apache-2.0, both files here), so that canon sets its own limits on a connection: a request body is limited here. The TLS features, the tests and the examples are left out.

canon-server keeps at most 256 connections. How much it reads from one follows the largest file its settings allow (`ServerConfig::most_bytes`).
