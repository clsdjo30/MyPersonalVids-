//! La documentation OpenAPI couvre chaque route déclarée dans le code (MAPI-02).

use std::collections::BTreeSet;

fn declared_routes() -> BTreeSet<(String, String)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut files = vec![];
    for sub in ["", "/routes", "/auth"] {
        for e in std::fs::read_dir(format!("{dir}{sub}")).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "rs") {
                files.push(std::fs::read_to_string(e.path()).unwrap());
            }
        }
    }
    let mut out = BTreeSet::new();
    for src in &files {
        // `.route("/chemin", get(h).post(h2))`
        for chunk in src.split(".route(").skip(1) {
            let Some(rest) = chunk.trim_start().strip_prefix('"') else { continue };
            let Some(end) = rest.find('"') else { continue };
            let path = rest[..end].replace("{*", "{");
            let tail = &rest[end..rest.find("\n        .route(").or(rest.find(";\n")).unwrap_or(rest.len()).min(rest.len())];
            for m in ["get", "post", "put", "patch", "delete"] {
                if tail.contains(&format!("{m}(")) || tail.contains(&format!("routing::{m}(")) {
                    out.insert((m.to_owned(), path.clone()));
                }
            }
        }
        // ressources CRUD génériques
        for chunk in src.split("path: \"").skip(1) {
            let p = &chunk[..chunk.find('"').unwrap()];
            for (m, sub) in [("get", ""), ("post", ""), ("get", "/{id}"), ("patch", "/{id}"), ("delete", "/{id}")] {
                out.insert((m.to_owned(), format!("{p}{sub}")));
            }
        }
    }
    out
}

#[test]
fn every_route_is_documented() {
    let doc: serde_yaml::Value = serde_yaml::from_str(include_str!("../../../docs/openapi.yaml")).unwrap();
    let routes = declared_routes();
    assert!(routes.len() > 100, "extraction des routes : {}", routes.len());
    let mut missing = vec![];
    for (m, p) in &routes {
        if doc["paths"][p.as_str()][m.as_str()].is_null() {
            missing.push(format!("{} {p}", m.to_uppercase()));
        }
    }
    assert!(missing.is_empty(), "routes non documentées (mettre à jour scripts/gen_openapi.py) : {missing:#?}");
}
