//! HTTP-API'et fra kontrakten.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use axum::extract::{self, Query, Request};
use axum::http::{Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

use crate::metrics::Metrics;
use crate::predict::{parse_date, predict_day, tomorrow};
use crate::store::Store;

const ROUTES: [&str; 4] = ["/predict", "/health", "/ready", "/metrics"];

/// Det, alle kald deler.
pub struct State {
    store: Store,
    metrics: Metrics,
}

impl State {
    pub fn new(data_dir: &Path) -> Result<State> {
        Ok(State {
            store: Store::new(data_dir),
            metrics: Metrics::new()?,
        })
    }
}

type Shared = extract::State<Arc<State>>;

pub fn router(state: Arc<State>) -> Router {
    Router::new()
        .route("/predict", get(predict))
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/metrics", get(prometheus))
        .fallback(|| async { error(StatusCode::NOT_FOUND, "Not Found") })
        .method_not_allowed_fallback(|| async { method_not_allowed() })
        .layer(middleware::from_fn_with_state(state.clone(), measure))
        .with_state(state)
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn method_not_allowed() -> Response {
    error(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed")
}

/// Tæller og tidtager alle kald, også dem der fejler.
async fn measure(extract::State(state): Shared, request: Request, next: Next) -> Response {
    let start = Instant::now();
    // Ukendte stier samles, så en scanner ikke kan lave ubegrænset mange serier.
    let path = request.uri().path();
    let route = ROUTES.into_iter().find(|r| *r == path).unwrap_or("other");
    // axum svarer selv på HEAD med GET-handleren; Python-serveren afviser HEAD.
    let response = if request.method() == Method::HEAD && route != "other" {
        method_not_allowed()
    } else {
        next.run(request).await
    };
    state
        .metrics
        .observe(route, response.status().as_u16(), start.elapsed());
    response
}

/// En panic i beregningen bliver til et 500-svar i stedet for en lukket forbindelse.
///
/// Arbejdet køres direkte på den async-tråd, der modtog kaldet. Det tager under et millisekund,
/// så det kan ikke betale sig at flytte det til `spawn_blocking`: målt med 1 CPU og 16 klienter
/// gav de mange ekstra tråde under halvt så mange kald/s og en p99 på 86 ms mod 3 ms.
/// Prisen er, at en genindlæsning af filerne (få millisekunder) får andre kald til at vente.
fn guarded(work: impl FnOnce() -> Response) -> Response {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        // Selve fejlen er allerede skrevet til loggen af Rusts panic-hook.
        error(StatusCode::INTERNAL_SERVER_ERROR, "intern fejl")
    })
}

async fn predict(
    extract::State(state): Shared,
    Query(parameters): Query<Vec<(String, String)>>,
) -> Response {
    // Står `date` flere gange, gælder den sidste (som i Python).
    let text = parameters.iter().rev().find(|(name, _)| name == "date");
    let date = match text {
        None => Some(tomorrow()),
        Some((_, text)) => parse_date(text),
    };
    let Some(date) = date else {
        return error(
            StatusCode::BAD_REQUEST,
            "date skal være en dato på formen YYYY-MM-DD",
        );
    };
    guarded(|| {
        let Some(model) = state.store.model() else {
            return error(StatusCode::SERVICE_UNAVAILABLE, "ingen model er indlæst");
        };
        let Some(prices) = state.store.prices() else {
            return error(StatusCode::NOT_FOUND, "der er ingen priser");
        };
        match predict_day(&model, &prices, date) {
            Ok(prediction) => Json(prediction).into_response(),
            Err(missing) => error(StatusCode::NOT_FOUND, &missing.to_string()),
        }
    })
}

async fn health() -> Response {
    Json(json!({ "status": "ok" })).into_response()
}

async fn ready(extract::State(state): Shared) -> Response {
    guarded(|| {
        if state.store.model().is_none() || state.store.prices().is_none() {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "model eller priser er ikke indlæst",
            );
        }
        Json(json!({ "status": "ready" })).into_response()
    })
}

async fn prometheus(extract::State(state): Shared) -> Response {
    guarded(|| match state.metrics.render(&state.store) {
        Ok(text) => {
            let content_type = "text/plain; version=0.0.4; charset=utf-8";
            ([(header::CONTENT_TYPE, content_type)], text).into_response()
        }
        Err(failure) => {
            eprintln!("ERROR {failure:#}");
            error(StatusCode::INTERNAL_SERVER_ERROR, "intern fejl")
        }
    })
}

#[cfg(test)]
mod tests;
