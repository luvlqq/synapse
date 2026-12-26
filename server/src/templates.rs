use std::io::{Cursor, Write};
use synapse_core::{Catalog, Contract, Kind, Metadata, Service};
use zip::{ZipWriter, write::SimpleFileOptions};

pub const TEMPLATES: &[&str] = &["go-http", "node-http"];

pub fn valid_id(id: &str) -> bool {
    id.len() <= 63
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.ends_with('-')
}

pub fn health(id: &str) -> Contract {
    Contract {
        id: format!("{id}-health"),
        name: "GET /health".into(),
        provider: id.into(),
        kind: Kind::Http,
        source: format!("repo://{id}/openapi.yaml#L6"),
        schema: Some("1.0.0".into()),
        aliases: vec![],
    }
}

pub fn archive(template: &str, service: &Service) -> Result<Vec<u8>, &'static str> {
    let id = &service.id;
    if !valid_id(id) {
        return Err(
            "ID сервиса должен начинаться с латинской буквы. Допустимы a–z, цифры и дефисы внутри ID, до 63 знаков.",
        );
    }

    // Go rejects Windows device names in module paths even on Unix.
    let folder = match id.as_bytes() {
        b"con"
        | b"aux"
        | b"nul"
        | b"prn"
        | [b'c', b'o', b'm', b'0'..=b'9']
        | [b'l', b'p', b't', b'0'..=b'9'] => format!("{id}-service"),
        _ => id.clone(),
    };
    let (runtime, test, start, manifest, sources) = match template {
        "go-http" => (
            "Go 1.22 или новее",
            "go test ./...",
            "go run .",
            (
                "go.mod",
                include_str!("../templates/go-http/go.mod").replace("synapse-service", &folder),
            ),
            [
                ("main.go", include_str!("../templates/go-http/main.go")),
                (
                    "main_test.go",
                    include_str!("../templates/go-http/main_test.go"),
                ),
                (
                    "Dockerfile",
                    include_str!("../templates/go-http/Dockerfile"),
                ),
            ],
        ),
        "node-http" => (
            "Node.js 22 или новее",
            "node --test",
            "node server.js",
            (
                "package.json",
                include_str!("../templates/node-http/package.json").replace("synapse-service", id),
            ),
            [
                (
                    "server.js",
                    include_str!("../templates/node-http/server.js"),
                ),
                (
                    "server.test.js",
                    include_str!("../templates/node-http/server.test.js"),
                ),
                (
                    "Dockerfile",
                    include_str!("../templates/node-http/Dockerfile"),
                ),
            ],
        ),
        _ => return Err("Неизвестный шаблон сервиса."),
    };

    let catalog = Catalog {
        project: Metadata {
            id: id.clone(),
            name: service.name.clone(),
            format: 1,
        },
        services: vec![service.clone()],
        contracts: vec![health(id)],
        links: vec![],
        checks: vec![],
        decisions: vec![],
    }
    .to_yaml()
    .map_err(|_| "Проверьте поля и ссылки сервиса.")?;
    let readme = format!(
        include_str!("../templates/README.md"),
        id = id,
        runtime = runtime,
        test = test,
        start = start
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    const ERROR: &str = "Не удалось создать ZIP-архив.";
    for (name, data) in sources.into_iter().chain([
        (manifest.0, manifest.1.as_str()),
        ("README.md", &readme),
        ("catalog.yaml", &catalog),
        ("openapi.yaml", include_str!("../templates/openapi.yaml")),
        (".gitignore", include_str!("../templates/gitignore")),
    ]) {
        zip.start_file(format!("{folder}/{name}"), SimpleFileOptions::default())
            .map_err(|_| ERROR)?;
        zip.write_all(data.as_bytes()).map_err(|_| ERROR)?;
    }
    Ok(zip.finish().map_err(|_| ERROR)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use synapse_core::Snapshot;
    use zip::ZipArchive;

    #[test]
    fn both_templates_include_a_portable_service_and_keep_metadata_out_of_code() {
        let mut service = Snapshot::demo().unwrap().catalog.services.remove(0);
        service.id = "api-1".into();
        service.name = "Платежи\n---\nprobe: payload-probe".into();
        assert_eq!(TEMPLATES, ["go-http", "node-http"]);
        for (template, files) in [
            ("go-http", ["go.mod", "main.go", "main_test.go"]),
            ("node-http", ["package.json", "server.js", "server.test.js"]),
        ] {
            let bytes = archive(template, &service).unwrap();
            let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
            for name in files.into_iter().chain([
                "README.md",
                ".gitignore",
                "Dockerfile",
                "openapi.yaml",
                "catalog.yaml",
            ]) {
                let mut file = zip.by_name(&format!("api-1/{name}")).unwrap();
                assert!(file.is_file() && file.enclosed_name().is_some());
                let mut text = String::new();
                file.read_to_string(&mut text).unwrap();
                assert!(!text.is_empty());
                if name == "catalog.yaml" {
                    let c = Catalog::parse(&text, vec![]).unwrap();
                    assert_eq!(c.services[0].name, service.name);
                    assert_eq!(c.services[0].owner, service.owner);
                    assert_eq!(c.contracts[0].provider, service.id);
                    assert_eq!(c.contracts[0].name, "GET /health");
                } else {
                    assert!(!text.contains("payload-probe"));
                }
            }
        }
    }

    #[test]
    fn reserved_windows_names_are_safe_in_zip_and_go_module_paths() {
        let mut service = Snapshot::demo().unwrap().catalog.services.remove(0);
        for id in ["con", "aux", "prn", "nul", "com1", "lpt9"] {
            service.id = id.into();
            let bytes = archive("go-http", &service).unwrap();
            let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
            let mut manifest = String::new();
            zip.by_name(&format!("{id}-service/go.mod"))
                .unwrap()
                .read_to_string(&mut manifest)
                .unwrap();
            assert!(manifest.starts_with(&format!("module example.com/{id}-service\n")));
        }
    }

    #[test]
    fn rejects_invalid_services_templates_and_unsafe_names() {
        let mut service = Snapshot::demo().unwrap().catalog.services.remove(0);
        assert!(archive("../custom", &service).is_err());
        for id in [
            "",
            "A",
            "1a",
            "a-",
            "../x",
            "a/b",
            "a_b",
            "a\nb",
            "тест",
            &"x".repeat(64),
        ] {
            service.id = id.into();
            assert!(archive("go-http", &service).is_err(), "{id:?}");
        }
        for length in [1, 63] {
            service.id = "x".repeat(length);
            assert!(archive("node-http", &service).is_ok());
        }
        service.repo = "file:///tmp".into();
        assert!(archive("node-http", &service).is_err());
    }
}
