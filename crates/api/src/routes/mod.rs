//! Assemblage des routes `/api/v1`.

pub mod assets;
pub mod catalog;
pub mod content;
pub mod insights;
pub mod jobs;
pub mod production;
pub mod system;

use crate::crud;
use crate::state::AppState;
use axum::Router;

pub fn api() -> Router<AppState> {
    let mut r = Router::new()
        .merge(crate::auth::routes::router())
        .merge(system::router())
        .merge(system::public_router())
        .merge(jobs::router())
        .merge(assets::router())
        .merge(assets::public_router())
        .merge(content::router())
        .merge(production::router())
        .merge(catalog::router())
        .merge(insights::router());
    for res in crud::ALL {
        r = r.merge(crud::router(res));
    }
    r
}
