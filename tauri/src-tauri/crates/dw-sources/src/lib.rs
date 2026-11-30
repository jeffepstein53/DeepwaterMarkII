//! The Sources tab's services (the Qt app's src/pages/sources): every declared source with the status shown for it.
//!
//! The status is the network health (dw_core::sources), except for Myfxbook, whose state is the account's (its calendar
//! RSS shares the host and answers even when the account is not connected). The Myfxbook account belongs to the
//! positioning domain; it is reached through its methods when they are registered (no compile-time link):
//!   `retail.state`  → {state: "connected"|"loggingIn"|"expired"|"error"|"notConnected", message, email}
//!   `retail.login`  {email, password} (the password is sent once to Myfxbook and never stored)
//!   `retail.logout`
use dw_core::Registry;
use serde::Deserialize;
use serde_json::{json, Value};

async fn has(m: &str) -> bool {
    dw_core::rpc::method_names().iter().any(|x| x == m)
}

/// Myfxbook's account state, or `available: false` when the positioning domain does not provide it.
async fn retail() -> Value {
    if !has("retail.state").await {
        return json!({ "available": false, "state": "notConnected", "message": "", "email": "" });
    }
    match dw_core::rpc::call("retail.state", Value::Null).await {
        Ok(Value::Object(mut o)) => {
            o.insert("available".into(), json!(true));
            Value::Object(o)
        }
        Ok(_) | Err(_) => json!({ "available": true, "state": "error", "message": "", "email": "" }),
    }
}

fn effective(status: &str, id: &str, disabled: bool, retail: &Value) -> String {
    if disabled {
        return "disabled".into();
    }
    if id == "myfxbook" && retail["available"].as_bool().unwrap_or(false) {
        return match retail["state"].as_str().unwrap_or("") {
            "connected" => "active",
            "error" | "expired" => "failing",
            _ => "waiting",
        }
        .into();
    }
    status.into()
}

#[derive(Deserialize)]
struct Login {
    email: String,
    password: String,
}

pub fn register(r: &mut Registry) {
    // DW_DATAMAP_DUMP=<file> (Sources graph test hook, test profiles): the graph's links as text, the Qt app's format
    r.method("sources.graphDump", |a: Value| async move {
        anyhow::ensure!(dw_core::settings::is_test_profile() || std::env::var_os("DW_DATAMAP_DUMP").is_some(), "DW_DATAMAP_DUMP only");
        let file = a["file"].as_str().unwrap_or_default();
        anyhow::ensure!(!file.is_empty(), "no file");
        std::fs::write(file, a["text"].as_str().unwrap_or_default())?;
        Ok(())
    });
    // every source with `effectiveStatus`, and Myfxbook's account
    r.method("sources.page", |_: Value| async {
        let rows = dw_core::rpc::call("sources.list", Value::Null).await.map_err(anyhow::Error::msg)?;
        let rt = retail().await;
        let mut out = vec![];
        for mut row in rows.as_array().cloned().unwrap_or_default() {
            let id = row["id"].as_str().unwrap_or("").to_string();
            let st = row["status"].as_str().unwrap_or("waiting").to_string();
            let disabled = dw_core::sources::is_disabled(&id);
            row["effectiveStatus"] = json!(effective(&st, &id, disabled, &rt));
            row["disabled"] = json!(disabled);
            out.push(row);
        }
        Ok(json!({ "sources": out, "retail": rt }))
    });
    r.method("sources.retail", |_: Value| async { Ok(retail().await) });
    r.method("sources.retailLogin", |a: Login| async move {
        anyhow::ensure!(has("retail.login").await, "Myfxbook login is not available in this build (method retail.login missing)");
        dw_core::rpc::call("retail.login", json!({ "email": a.email, "password": a.password })).await.map_err(anyhow::Error::msg)?;
        Ok(retail().await)
    });
    r.method("sources.retailLogout", |_: Value| async {
        anyhow::ensure!(has("retail.logout").await, "Myfxbook logout is not available in this build (method retail.logout missing)");
        dw_core::rpc::call("retail.logout", Value::Null).await.map_err(anyhow::Error::msg)?;
        Ok(retail().await)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn myfxbook_follows_the_account() {
        let rt = json!({ "available": true, "state": "connected" });
        assert_eq!(effective("failing", "myfxbook", false, &rt), "active");
        assert_eq!(effective("active", "myfxbook", true, &rt), "disabled");
        assert_eq!(effective("active", "fred", false, &rt), "active");
        let none = json!({ "available": false });
        assert_eq!(effective("active", "myfxbook", false, &none), "active");
    }
}
