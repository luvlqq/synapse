use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use synapse_core::{Project, Snapshot};

struct Tool {
    name: &'static str,
    argument: &'static str,
    description: &'static str,
}

const TOOLS: [Tool; 4] = [
    Tool {
        name: "search_context",
        argument: "query",
        description: "Найти сервисы по имени, владельцу, назначению, системе или стадии, а также контракты и принятые решения.",
    },
    Tool {
        name: "get_service",
        argument: "service_id",
        description: "Получить назначение, владельца, документацию, пробелы, контракты, зависимости и решения сервиса.",
    },
    Tool {
        name: "get_impact",
        argument: "contract_id",
        description: "Показать потребителей контракта, возможные косвенные связи, проверки QA и пробелы.",
    },
    Tool {
        name: "list_quality",
        argument: "service_id",
        description: "Показать пробелы в описании сервисов, контрактов и проверок QA. Для следующей страницы передайте next_offset как offset в том же снимке.",
    },
];

impl Tool {
    fn schema(&self) -> Value {
        let mut properties = json!({ (self.argument): {"type":"string","minLength":1} });
        if matches!(self.name, "search_context" | "list_quality") {
            properties["limit"] = json!({"type":"integer","minimum":1,"maximum":10,"default":10});
        }
        let required = if self.name == "list_quality" {
            properties["offset"] = json!({"type":"integer","minimum":0,"default":0});
            json!([])
        } else {
            json!([self.argument])
        };
        json!({
            "name":self.name, "description":self.description,
            "annotations":{"readOnlyHint":true, "openWorldHint":false},
            "inputSchema":{"type":"object","properties":properties,
                "required":required,"additionalProperties":false}
        })
    }

    fn parse(params: &Value) -> Option<(&'static Self, &str, usize, usize)> {
        let tool = TOOLS.iter().find(|t| params["name"] == t.name)?;
        let quality = tool.name == "list_quality";
        let args = match params.get("arguments") {
            Some(v) => v.as_object()?,
            None => return quality.then_some((tool, "", 10, 0)),
        };
        let value = match args.get(tool.argument) {
            None if quality => "",
            Some(v) => v.as_str().map(str::trim).filter(|s| !s.is_empty())?,
            _ => return None,
        };
        if args.keys().any(|key| {
            key != tool.argument
                && !(quality && key == "offset")
                && !((quality || tool.name == "search_context") && key == "limit")
        }) {
            return None;
        }
        let limit = match args.get("limit") {
            None => 10,
            Some(n) => n.as_u64().filter(|n| (1..=10).contains(n))? as usize,
        };
        let offset = match args.get("offset") {
            None => 0,
            Some(n) => usize::try_from(n.as_u64()?).ok()?,
        };
        Some((tool, value, limit, offset))
    }
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn serve(mut snapshot: impl FnMut() -> Result<Snapshot, String>) -> io::Result<()> {
    let mut initialized = false;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        let size = input.by_ref().take(65537).read_until(b'\n', &mut line)?;
        if size == 0 {
            return Ok(());
        }
        if size > 65536 {
            if line.last() != Some(&b'\n') {
                input.skip_until(b'\n')?;
            }
            writeln!(
                output,
                "{}",
                error(&Value::Null, -32600, "Request too large")
            )?;
            continue;
        }
        let Ok(request) = serde_json::from_slice::<Value>(&line) else {
            writeln!(output, "{}", error(&Value::Null, -32700, "Parse error"))?;
            continue;
        };
        let id = &request["id"];
        let params = &request["params"];
        if request["jsonrpc"] != "2.0"
            || !request["method"].is_string()
            || (request.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            writeln!(output, "{}", error(&Value::Null, -32600, "Invalid Request"))?;
            continue;
        }
        if id.is_null() {
            continue;
        }
        let response = match request["method"].as_str().unwrap() {
            "ping" => Ok(json!({})),
            "initialize" if !initialized => {
                initialized = true;
                let version = params["protocolVersion"]
                    .as_str()
                    .filter(|v| matches!(*v, "2025-03-26" | "2025-06-18"))
                    .unwrap_or("2025-11-25");
                Ok(
                    json!({"protocolVersion": version, "capabilities":{"tools":{}},
                    "serverInfo":{"name":"synapse","version":env!("CARGO_PKG_VERSION")}}),
                )
            }
            _ if !initialized => Err(error(id, -32002, "Server not initialized")),
            "tools/list" => Ok(json!({"tools":TOOLS.iter().map(Tool::schema).collect::<Vec<_>>()})),
            "tools/call" => match Tool::parse(params) {
                None => Err(error(id, -32602, "Unknown tool or invalid arguments")),
                Some((tool, key, limit, offset)) => match snapshot() {
                    Err(_) => Err(error(
                        id,
                        -32603,
                        "Нет корректного снимка выбранного проекта",
                    )),
                    Ok(current) => {
                        let context = current.context_page(tool.name, key, limit, offset);
                        Ok(
                            json!({"content":[{"type":"text","text":context.to_string()}],
                            "structuredContent":context, "isError":context.get("error").is_some()}),
                        )
                    }
                },
            },
            _ => Err(error(id, -32601, "Method not found")),
        };
        let message = match response {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(message) => message,
        };
        writeln!(output, "{message}")?;
        output.flush()?;
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "--pilot" => serve(Snapshot::pilot),
        [arg] if arg == "--demo" => serve(Snapshot::demo),
        [repo, branch, project_id] => {
            let mut project = Project::open(
                Path::new(repo),
                branch.to_str().ok_or("Некорректная ветка")?,
            )?;
            let mut refresh = || {
                let current = project.refresh().map_err(
                    |_| "Не удалось открыть снимок. Проверьте ветку и каталог в приложении.",
                )?;
                if Some(current.catalog.project.id.as_str()) != project_id.to_str() {
                    return Err(String::from("ID проекта не совпадает"));
                }
                Ok(current)
            };
            refresh()?;
            serve(refresh)
        }
        _ => {
            return Err(
                "Usage: synapse-mcp <repo> <branch> <project_id> | --demo | --pilot".into(),
            );
        }
    }
    .map_err(|e| e.to_string())
}
