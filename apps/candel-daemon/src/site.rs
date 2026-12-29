//! First-party, read-only browser desk. Only the exact public files are embedded.
use axum::{
    http::header,
    response::{IntoResponse, Response},
    routing::get,
    Router,
};

const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self' https://api.twelvedata.com https://api.exchange.coinbase.com; worker-src 'self'; manifest-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";
pub fn document(text: &'static str) -> Response {
    let source = text
        .replace(
            "data-candel-target=\"static\"",
            "data-candel-target=\"node\"",
        )
        .replace(
            "data-candel-spot=\"restricted\"",
            "data-candel-spot=\"local\"",
        );
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, POLICY),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        source,
    )
        .into_response()
}
macro_rules! file {
    ($path:literal, $mime:literal) => {
        get(|| async {
            (
                [
                    (header::CONTENT_TYPE, $mime),
                    (header::CACHE_CONTROL, "no-cache"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                include_str!(concat!("../../candel-site/", $path)),
            )
        })
    };
}
pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(
            "/",
            get(|| async { document(include_str!("../../candel-site/index.html")) }),
        )
        .route(
            "/app",
            get(|| async { axum::response::Redirect::permanent("/app/") }),
        )
        .route(
            "/app/",
            get(|| async { document(include_str!("../../candel-site/app/index.html")) }),
        )
        .route(
            "/app/file-worker.mjs",
            file!("app/file-worker.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/mobile/file-worker.mjs",
            file!("mobile/file-worker.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/local-worker-entry.mjs",
            file!(
                "js/local-worker-entry.mjs",
                "text/javascript; charset=utf-8"
            ),
        )
        .route(
            "/js/price-file-worker.mjs",
            file!("js/price-file-worker.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/twse-file-controls.mjs",
            file!(
                "js/twse-file-controls.mjs",
                "text/javascript; charset=utf-8"
            ),
        )
        .route(
            "/js/twse-file-worker.mjs",
            file!("js/twse-file-worker.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/twse-issuer-file.mjs",
            file!("js/twse-issuer-file.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/account-pins.mjs",
            file!("js/account-pins.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/reports/tpex",
            get(|| async { axum::response::Redirect::permanent("/reports/tpex/") }),
        )
        .route(
            "/reports/tpex/",
            get(|| async { document(include_str!("../../candel-site/reports/tpex/index.html")) }),
        )
        .route(
            "/open-data/tpex-venue-evidence.json",
            file!(
                "open-data/tpex-venue-evidence.json",
                "application/json; charset=utf-8"
            ),
        )
        .route(
            "/open-data/tpex-complete-codes.json",
            file!(
                "open-data/tpex-complete-codes.json",
                "application/json; charset=utf-8"
            ),
        )
        .route(
            "/open-data/tpex-all-issues.json",
            file!(
                "open-data/tpex-all-issues.json",
                "application/json; charset=utf-8"
            ),
        )
        .route(
            "/reports/taiwan",
            get(|| async { axum::response::Redirect::permanent("/reports/taiwan/") }),
        )
        .route(
            "/reports/taiwan/",
            get(|| async { document(include_str!("../../candel-site/reports/taiwan/index.html")) }),
        )
        .route(
            "/reports/taiwan/board.mjs",
            file!("reports/taiwan/board.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/reports/taiwan/board.css",
            file!("reports/taiwan/board.css", "text/css; charset=utf-8"),
        )
        .route(
            "/open-data/twse-daily-report.json",
            file!(
                "open-data/twse-daily-report.json",
                "application/json; charset=utf-8"
            ),
        )
        .route(
            "/open-data/twse-observations.json",
            file!(
                "open-data/twse-observations.json",
                "application/json; charset=utf-8"
            ),
        )
        .route("/favicon.svg", file!("favicon.svg", "image/svg+xml"))
        .route("/og-card.svg", file!("og-card.svg", "image/svg+xml"))
        .route(
            "/market.css",
            file!("market.css", "text/css; charset=utf-8"),
        )
        .route(
            "/js/home.mjs",
            file!("js/home.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/desk.mjs",
            file!("js/desk.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/market.mjs",
            file!("js/market.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/decimal.mjs",
            file!("js/decimal.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/chart.mjs",
            file!("js/chart.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/import.mjs",
            file!("js/import.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/catalog.mjs",
            file!("js/catalog.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/catalog-worker.mjs",
            file!("js/catalog-worker.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/us-reference.mjs",
            file!("js/us-reference.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/us-file-index.mjs",
            file!("js/us-file-index.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/us-file-worker.mjs",
            file!("js/us-file-worker.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/us-file-client.mjs",
            file!("js/us-file-client.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/open-observations.mjs",
            file!("js/open-observations.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/quote.mjs",
            file!("js/quote.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/studies.mjs",
            file!("js/studies.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/node-reference.mjs",
            file!("js/node-reference.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/node-source.mjs",
            file!("js/node-source.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/app/sw.js",
            file!("app/sw.js", "text/javascript; charset=utf-8"),
        )
        .route(
            "/mobile/sw.js",
            file!("mobile/sw.js", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/account.mjs",
            file!("js/account.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/offline.mjs",
            file!("js/offline.mjs", "text/javascript; charset=utf-8"),
        )
        .route(
            "/js/sw-core.js",
            file!("js/sw-core.js", "text/javascript; charset=utf-8"),
        )
        .route("/NOTICE", get(|| async { include_str!("../../../NOTICE") }))
        .route(
            "/LICENSE",
            get(|| async { include_str!("../../../LICENSE") }),
        )
}
