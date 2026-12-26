use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

#[derive(Debug, PartialEq)]
pub(crate) struct Dependency {
    pub name: String,
    pub category: &'static str,
    pub evidence: String,
    pub line: usize,
}

pub(crate) fn sql(query: &str, usage: Option<usize>, deps: &mut Vec<Dependency>) {
    // shortcut: skip statements with dollar-quoted bodies until SQL parsing is dialect-aware.
    static DOLLAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\$(?:[a-zA-Z_][a-zA-Z_0-9]*)?\$").unwrap());
    if DOLLAR.is_match(query) {
        return;
    }
    static TABLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?ix)
        --[^\n]* | /\*(?s:.*?)(?:\*/|\z) | '(?:''|[^'])*(?:'|\z)
        | \b(?<verb>delete\s+from|insert\s+into|update|from|join)\s+
        (?:only\s+)?(?<table>"?[a-z_][a-z_0-9]{0,62}"?(?:\."?[a-z_][a-z_0-9]{0,62}"?)?)
        (?:\s|[,;)]|\(|\z)"#,
        )
        .unwrap()
    });
    let (mut offset, mut line) = (0, 1);
    for cap in TABLE.captures_iter(query) {
        let Some(table) = cap.name("table") else {
            continue;
        };
        line += query[offset..table.start()]
            .bytes()
            .filter(|b| *b == b'\n')
            .count();
        offset = table.start();
        let table = table.as_str().replace('"', "");
        if matches!(
            table.to_ascii_lowercase().as_str(),
            "set" | "select" | "of" | "skip" | "nowait" | "unnest"
        ) {
            continue;
        }
        let op = match cap["verb"]
            .split_whitespace()
            .next()
            .unwrap()
            .to_ascii_lowercase()
            .as_str()
        {
            "delete" => "DELETE",
            "insert" => "INSERT",
            "update" => "UPDATE",
            _ => "SELECT",
        };
        deps.push(Dependency {
            name: "SQL".into(),
            category: "database",
            evidence: format!("{op} {table}"),
            line: usage.unwrap_or(line),
        });
    }
}

// shortcut: resolve well-known client constructors and HTTP hints in the same
// file. Cross-file configuration needs a separate data-flow analysis.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
    //[^\n]* | /\*(?s:.*?)(?:\*/|\z)
    | "(?:\\.|[^"\\])*" | '(?:\\.|[^'\\])*' | \x60[^\x60]*\x60
    | (?m:^\s*package\s+(?<package>crm|symbiosis)\b)
    | \bsqlx?\.(?:Open|Connect)\(\s*"(?<driver>postgres|pgx|mysql)"\s*,
    | \b(?<call>
          postgres\.Open | pgx(?:pool)?\.(?:Connect|New)
        | kafka(?:go)?\.(?:NewReader|NewWriter|Writer)
        | ethclient\.(?:DialContext|Dial|NewClient)
        | (?:vault|api)\.NewClient | redis\.(?:NewClient|NewClusterClient)
        | bot\.New | tgbotapi\.NewBotAPI | minio\.New
        | http\.(?:NewRequestWithContext|NewRequest|Get|PostForm|Post)
        | fetch | axios\.(?:get|post|request)
        | new\s+(?:Bot|TelegramBot|Telegraf|TonClient4?|S3Client)
      )\s*[({]
    | \bDialTron\s*\(
"#,
    )
    .unwrap()
});

fn known_host(value: &str) -> Option<(&'static str, &'static str)> {
    if !value.starts_with("https://") && !value.starts_with("http://") {
        return None;
    }
    match url::Url::parse(value).ok()?.host_str()? {
        "api.telegram.org" => Some(("Telegram Bot API", "api")),
        "api.binance.com" => Some(("Binance", "api")),
        "tonapi.io" | "testnet.tonapi.io" => Some(("TonAPI", "api")),
        "toncenter.com" | "testnet.toncenter.com" => Some(("TON RPC", "rpc")),
        _ => None,
    }
}

pub(crate) fn extract(path: &str, text: &str) -> Vec<Dependency> {
    if path.ends_with(".sql") {
        let mut deps = vec![];
        if text.lines().any(|l| l.trim_start().starts_with("-- name:")) {
            sql(text, None, &mut deps);
        }
        return deps;
    }
    if path.ends_with("_test.go")
        || path.contains(".test.")
        || path.contains(".spec.")
        || path.ends_with(".pb.go")
    {
        return vec![];
    }
    let go = match path.rsplit('.').next() {
        Some("go") => true,
        Some("ts" | "tsx" | "js" | "jsx") => false,
        _ => return vec![],
    };
    let mut calls = Vec::new();
    let mut literals = HashSet::new();
    let mut targets = Vec::new();
    let mut last = 0;
    let mut line = 1;
    for m in TOKEN.captures_iter(text) {
        let token = m.get(0).unwrap();
        let value = token.as_str();
        if let Some(call) = m.name("call").or_else(|| m.name("driver")) {
            line += text[last..token.start()]
                .bytes()
                .filter(|c| *c == b'\n')
                .count();
            last = token.start();
            let args = text[token.end()..].trim_start();
            let url_arg = match call.as_str() {
                "http.NewRequestWithContext" => args.splitn(3, ',').nth(2),
                "http.NewRequest" => args.split_once(',').map(|(_, url)| url),
                _ => Some(args),
            }
            .unwrap_or_default()
            .trim_start();
            let literal = url_arg
                .strip_prefix(['\'', '"', '`'])
                .and_then(|s| s.split(['\'', '"', '`']).next());
            calls.push((call.as_str(), line, literal));
        } else if let Some(package) = m.name("package").filter(|_| go) {
            targets.push((
                if package.as_str() == "crm" {
                    "CRM"
                } else {
                    "Symbiosis"
                },
                "api",
            ));
        } else if value.starts_with(['"', '\'', '`']) {
            let literal = &value[1..value.len() - 1];
            literals.insert(literal);
            match literal {
                "getblockcount" | "getblockhash" | "sendrawtransaction" | "getrawtransaction"
                | "estimatesmartfee" => targets.push(("Bitcoin RPC", "rpc")),
                "/accountStates" | "/jetton/wallets" => targets.push(("TON RPC", "rpc")),
                s if go && let Some(target) = known_host(s) => targets.push(target),
                _ => {}
            }
        } else if go && value.starts_with("DialTron") {
            targets.push(("TRON API", "api"));
        }
    }
    let has = |pkg: &str| literals.contains(pkg);
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for (call, line, literal) in calls {
        let mut add = |name: &'static str, category: &'static str, evidence: &'static str| {
            if seen.insert((name, evidence)) {
                result.push(Dependency {
                    name: name.into(),
                    category,
                    evidence: evidence.into(),
                    line,
                });
            }
        };
        match call {
            "pgx" | "postgres" if go => add("PostgreSQL", "database", "SQL driver"),
            "mysql" if go => add("MySQL", "database", "SQL driver"),
            "postgres.Open" if go && has("gorm.io/driver/postgres") => {
                add("PostgreSQL", "database", "postgres.Open")
            }
            "pgx.Connect" | "pgxpool.New" | "pgxpool.Connect"
                if go
                    && literals
                        .iter()
                        .any(|pkg| pkg.starts_with("github.com/jackc/pgx/")) =>
            {
                add("PostgreSQL", "database", "pgx")
            }
            "kafka.NewReader" | "kafkago.NewReader"
                if go && has("github.com/segmentio/kafka-go") =>
            {
                add("Kafka", "broker", "consumer · kafka.NewReader")
            }
            "kafka.Writer" | "kafkago.Writer" | "kafka.NewWriter" | "kafkago.NewWriter"
                if go && has("github.com/segmentio/kafka-go") =>
            {
                add("Kafka", "broker", "producer · kafka.Writer")
            }
            "ethclient.Dial" | "ethclient.DialContext" | "ethclient.NewClient"
                if go && has("github.com/ethereum/go-ethereum/ethclient") =>
            {
                add("EVM RPC", "rpc", "ethclient")
            }
            "vault.NewClient" | "api.NewClient" if go && has("github.com/hashicorp/vault/api") => {
                add("Vault", "storage", "vault.NewClient")
            }
            "redis.NewClient" | "redis.NewClusterClient"
                if go
                    && (has("github.com/redis/go-redis/v9")
                        || has("github.com/go-redis/redis/v8")) =>
            {
                add("Redis", "database", "redis.NewClient")
            }
            "bot.New" if go && has("github.com/go-telegram/bot") => {
                add("Telegram Bot API", "api", "bot.New")
            }
            "tgbotapi.NewBotAPI"
                if go
                    && literals.iter().any(|pkg| {
                        pkg.starts_with("github.com/go-telegram-bot-api/telegram-bot-api")
                    }) =>
            {
                add("Telegram Bot API", "api", "tgbotapi.NewBotAPI")
            }
            "minio.New" if go && has("github.com/minio/minio-go/v7") => {
                add("S3", "storage", "minio.New")
            }
            "new Bot" | "new Telegraf" | "new TelegramBot"
                if !go && (has("grammy") || has("telegraf") || has("node-telegram-bot-api")) =>
            {
                add("Telegram Bot API", "api", "Telegram SDK")
            }
            "new TonClient" | "new TonClient4" if !go && (has("@ton/ton") || has("ton")) => {
                add("TON RPC", "rpc", "TonClient")
            }
            "new S3Client" if !go && has("@aws-sdk/client-s3") => add("S3", "storage", "S3Client"),
            c if go && c.starts_with("http.")
                || !go && (c == "fetch" || c.starts_with("axios.")) =>
            {
                if let Some((name, category)) = literal.and_then(known_host) {
                    add(name, category, "HTTP");
                } else if go && literal.is_none() {
                    for &(name, category) in &targets {
                        add(name, category, "HTTP · признаки в одном файле")
                    }
                    targets.clear();
                }
            }
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_clients_use_fixed_labels_and_line_numbers() {
        let text = r#"import (
    "gorm.io/driver/postgres"
    "github.com/ethereum/go-ethereum/ethclient"
    kafkago "github.com/segmentio/kafka-go"
  )
  db := gorm.Open(postgres.Open(dsn))
  client, err := ethclient.DialContext(ctx, target)
  reader := kafkago.NewReader(kafkago.ReaderConfig{Topic: cfg.Topic})
  writer := &kafkago.Writer{Topic: cfg.Topic}
  reader2 := kafkago.NewReader(config)"#;
        let found = extract("app.go", text);
        assert_eq!(
            found
                .iter()
                .map(|d| (d.name.as_str(), d.line))
                .collect::<Vec<_>>(),
            [
                ("PostgreSQL", 6),
                ("EVM RPC", 7),
                ("Kafka", 8),
                ("Kafka", 9)
            ]
        );
        assert!(found[2].evidence.contains("consumer"));
        assert!(found[3].evidence.contains("producer"));
    }
    #[test]
    fn transport_and_service_hint_must_both_be_present() {
        for (hint, expected) in [
            ("package crm", "CRM"),
            ("package symbiosis", "Symbiosis"),
            (r#"n.call("getblockcount")"#, "Bitcoin RPC"),
            (r#"c.get("/accountStates")"#, "TON RPC"),
            (
                r#"base = "https://api.telegram.org/bot""#,
                "Telegram Bot API",
            ),
            (r#"base = "https://api.binance.com""#, "Binance"),
        ] {
            assert!(extract("client.go", hint).is_empty());
            let found = extract(
                "client.go",
                &format!(
                    "{hint}\nreq, err := http.NewRequestWithContext(ctx, method, rawURL, nil)"
                ),
            );
            assert_eq!(found.len(), 1, "{expected}");
            assert_eq!(found[0].name, expected);
            assert_eq!(found[0].line, 2);
        }
    }
    #[test]
    fn ignores_comments_strings_tests_and_non_runtime_imports() {
        let source = r#"import "github.com/segmentio/kafka-go"
   // kafka.NewReader(config)
   /* package crm
      reader := &kafka.Writer{}
   */
   s := "vault.NewClient()"
   fake := `kafka.NewWriter()`
   http.NewRequestWithContext(ctx, "GET", "https://api.telegram.org.invalid/", nil)
   "#;
        assert!(extract("client.go", source).is_empty());
        assert!(
            extract(
                "rpc_test.go",
                "import \"github.com/segmentio/kafka-go\"\nkafka.NewReader(opts)"
            )
            .is_empty()
        );
        assert!(extract("example.md", "package crm\nhttp.Get(url)").is_empty());
    }
    #[test]
    fn js_detects_allowlisted_clients_without_echoing_arguments() {
        let source = r#"import {Bot} from 'grammy';
   import { TonClient } from '@ton/ton'
   const bot = new Bot(credential)
   const ton = new TonClient(opts)
   fetch('https://tonapi.io/v2/anything?apiKey=example')"#;
        let found = extract("client.ts", source);
        assert_eq!(
            found.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["Telegram Bot API", "TON RPC", "TonAPI"]
        );
        assert!(!format!("{found:?}").contains("example"));
        assert!(extract("client.test.ts", source).is_empty());
    }

    #[test]
    fn distinguishes_driver_names_and_local_clients() {
        let local = "redis.NewClient(opts)\nminio.New(opts)\npgx.Connect(ctx,dsn)\ntgbotapi.NewBotAPI(key)\napi.NewClient(opts)";
        assert!(extract("local.go", local).is_empty());
        let clients = r#"import (
           "github.com/redis/go-redis/v9"
           "github.com/minio/minio-go/v7"
           "github.com/jackc/pgx/v5"
           "github.com/hashicorp/vault/api"
        )
        redis.NewClient(opts)
        minio.New(opts)
        pgx.Connect(ctx,dsn)
        api.NewClient(opts)
        sql.Open("mysql",dsn)"#;
        let found = extract("clients.go", clients);
        assert_eq!(
            found.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["Redis", "S3", "PostgreSQL", "Vault", "MySQL"]
        );
    }
}

#[test]
fn attributes_direct_urls_to_their_own_request() {
    let source = "fetch('/internal')\nfetch('https://api.telegram.org/example')\nfetch('https://api.binance.com/example')";
    let calls = extract("outside.ts", source);
    assert_eq!(calls.iter().map(|d| d.line).collect::<Vec<_>>(), [2, 3]);
    assert!(
        extract(
            "local.ts",
            "const docs = 'https://api.telegram.org/'\nfetch('/internal')"
        )
        .is_empty()
    );
}
