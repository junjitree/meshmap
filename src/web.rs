//! The page and what it reads.

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::{Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};

use crate::config::Map;
use crate::ingest::{Mesh, now};
use crate::store::{Filter, Millis, Store, Window};
use crate::view::{FilterQuery, NodeView, ReceptionView};

/// Most bars the activity chart can ask for.
const MAX_SLOTS: u16 = 400;
/// Most nodes, names or types one filter can have.
const MAX_FILTER: usize = 20;
/// Longest time one activity chart can cover: a week.
const MAX_SPAN: Millis = 7 * 24 * 60 * 60 * 1000;

/// Scripts only from here. The map library needs the rest: it starts its worker
/// from this server, draws icons from memory, and reads map tiles.
const CONTENT_POLICY: &str = "default-src 'none'; script-src 'self'; worker-src 'self' blob:; \
    style-src 'self'; font-src 'self'; img-src 'self' data: blob:; \
    connect-src 'self' https://tiles.openfreemap.org; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Clone)]
struct App {
    mesh: Arc<Mesh>,
    map: Map,
}

pub fn router(mesh: Arc<Mesh>, map: Map) -> Router {
    assets()
        .route("/api/info", get(info))
        .route("/api/nodes", get(nodes))
        .route("/api/senders", get(senders))
        .route("/api/packets", get(packets))
        .route("/api/activity", get(activity))
        .route("/api/live", get(live))
        .route("/health", get(|| async { "ok" }))
        .with_state(App { mesh, map })
        .layer(middleware::from_fn(security_headers))
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_POLICY),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const JSON: &str = "application/json";
const SVG: &str = "image/svg+xml";
const WOFF2: &str = "font/woff2";

/// Files built into the program: where each is served, its type, its content.
const ASSETS: &[(&str, &str, &[u8])] = &[
    ("/", HTML, include_bytes!("../web/index.html")),
    ("/icon.svg", SVG, include_bytes!("../web/icon.svg")),
    ("/style.css", CSS, include_bytes!("../web/style.css")),
    ("/app.js", JS, include_bytes!("../web/app.js")),
    ("/feed.js", JS, include_bytes!("../web/feed.js")),
    ("/filter.js", JS, include_bytes!("../web/filter.js")),
    ("/key.js", JS, include_bytes!("../web/key.js")),
    ("/live-map.js", JS, include_bytes!("../web/live-map.js")),
    ("/panel.js", JS, include_bytes!("../web/panel.js")),
    ("/playback.js", JS, include_bytes!("../web/playback.js")),
    ("/sound.js", JS, include_bytes!("../web/sound.js")),
    ("/storage.js", JS, include_bytes!("../web/storage.js")),
    ("/switches.js", JS, include_bytes!("../web/switches.js")),
    ("/timeline.js", JS, include_bytes!("../web/timeline.js")),
    (
        "/map-style.json",
        JSON,
        include_bytes!("../web/map-style.json"),
    ),
    (
        "/fonts/instrument-sans.woff2",
        WOFF2,
        include_bytes!("../web/fonts/instrument-sans.woff2"),
    ),
    (
        "/vendor/maplibre-gl-6.23.1/maplibre-gl.mjs",
        JS,
        include_bytes!("../web/vendor/maplibre-gl-6.23.1/maplibre-gl.mjs"),
    ),
    (
        "/vendor/maplibre-gl-6.23.1/maplibre-gl-worker.mjs",
        JS,
        include_bytes!("../web/vendor/maplibre-gl-6.23.1/maplibre-gl-worker.mjs"),
    ),
    (
        "/vendor/maplibre-gl-6.23.1/maplibre-gl.css",
        CSS,
        include_bytes!("../web/vendor/maplibre-gl-6.23.1/maplibre-gl.css"),
    ),
];

fn assets() -> Router<App> {
    ASSETS
        .iter()
        .fold(Router::new(), |router, &(path, kind, content)| {
            // The library's folder name has its version, so it never changes.
            let cache = match path.starts_with("/vendor/") {
                true => "public, max-age=31536000, immutable",
                false => "no-cache",
            };
            let headers = [(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, cache)];
            router.route(path, get(move || async move { (headers, content) }))
        })
}

#[derive(Serialize)]
struct Info {
    map: Map,
    now: Millis,
}

async fn info(State(app): State<App>) -> Json<Info> {
    Json(Info {
        map: app.map,
        now: now(),
    })
}

/// A database error. The details go to the log, not to the visitor.
struct Failure(rusqlite::Error);

impl From<rusqlite::Error> for Failure {
    fn from(e: rusqlite::Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        eprintln!("meshmap: database: {}", self.0);
        StatusCode::INTERNAL_SERVER_ERROR.into_response()
    }
}

async fn nodes(State(app): State<App>) -> Result<Json<Vec<NodeView>>, Failure> {
    let nodes = app.mesh.store().nodes()?;
    Ok(Json(nodes.iter().map(NodeView::from).collect()))
}

async fn senders(State(app): State<App>) -> Result<Json<Vec<String>>, Failure> {
    Ok(Json(app.mesh.store().senders()?))
}

/// Reads a `filter` parameter, which is a [`FilterQuery`] as JSON.
fn parse_filter(text: Option<&str>) -> Option<FilterQuery> {
    let query: FilterQuery = match text {
        Some(text) => serde_json::from_str(text).ok()?,
        None => FilterQuery::default(),
    };
    (query.longest() <= MAX_FILTER).then_some(query)
}

fn resolve_filter(query: &FilterQuery, store: &Store) -> rusqlite::Result<Filter> {
    if query.is_empty() {
        return Ok(Filter::default());
    }
    Ok(query.resolve(&store.nodes()?, &store.forwarders()?))
}

#[derive(Deserialize)]
struct PacketQuery {
    from: Option<Millis>,
    to: Option<Millis>,
    before: Option<Millis>,
    filter: Option<String>,
}

#[derive(Serialize)]
struct PacketPage {
    receptions: Vec<ReceptionView>,
    /// Whether the window holds more than one page.
    more: bool,
}

/// `?from=&to=` reads forward, `?before=` reads back.
async fn packets(
    State(app): State<App>,
    Query(query): Query<PacketQuery>,
) -> Result<Response, Failure> {
    let window = match (query.from, query.to, query.before) {
        (Some(from), Some(to), None) => Window::Forward { from, to },
        (None, None, Some(before)) => Window::Before(before),
        _ => return Ok(StatusCode::BAD_REQUEST.into_response()),
    };
    let Some(filter) = parse_filter(query.filter.as_deref()) else {
        return Ok(StatusCode::BAD_REQUEST.into_response());
    };
    let store = app.mesh.store();
    let filter = resolve_filter(&filter, &store)?;
    let (receptions, more) = store.receptions(window, &filter)?;
    let forwarders = store.forwarders()?;
    Ok(Json(PacketPage {
        more,
        receptions: receptions
            .iter()
            .map(|r| ReceptionView::new(r, &forwarders))
            .collect(),
    })
    .into_response())
}

#[derive(Deserialize)]
struct ActivityQuery {
    from: Millis,
    to: Millis,
    slots: u16,
    filter: Option<String>,
}

async fn activity(
    State(app): State<App>,
    Query(query): Query<ActivityQuery>,
) -> Result<Response, Failure> {
    let span = query.to.saturating_sub(query.from);
    if !(1..=MAX_SPAN).contains(&span) || !(1..=MAX_SLOTS).contains(&query.slots) {
        return Ok(StatusCode::BAD_REQUEST.into_response());
    }
    let Some(filter) = parse_filter(query.filter.as_deref()) else {
        return Ok(StatusCode::BAD_REQUEST.into_response());
    };
    let store = app.mesh.store();
    let filter = resolve_filter(&filter, &store)?;
    let counts = store.activity(query.from, query.to, query.slots, &filter)?;
    Ok(Json(counts).into_response())
}

async fn live(State(app): State<App>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let updates = BroadcastStream::new(app.mesh.updates()).map(|update| {
        Ok(match update {
            Ok(update) => Event::default().event(update.event).data(&*update.json),
            // This page fell too far behind, so it should load again.
            Err(_) => Event::default().event("missed").data(""),
        })
    });
    Sse::new(updates).keep_alive(KeepAlive::default())
}
