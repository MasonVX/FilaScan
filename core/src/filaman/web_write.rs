//! A network request may open the prompt, never authorize a physical write.
use super::*;

pub(crate) struct WebRequest {
    pub scope: FilaManScope,
    pub id: u64,
    pub issued_at: String,
    pub name: String,
}

impl FilaManService {
    pub fn receive_web_write(self: &Rc<Self>, id: u64) -> Result<(), &'static str> {
        let scope = self.scope().ok_or("Not registered")?;
        if !self.can_write_tags() || !self.plugin_features.get().is_some_and(|f| f.web_write) || self.is_offline() || self.web_busy.replace(true) {
            return Err("Web write unavailable");
        }
        let service = self.clone();
        let spawner = self.framework.borrow().spawner;
        if spawner
            .spawn_heap(async move {
                let issued_at = match service.pending_web_stamp(&scope, id).await {
                    Ok(stamp) => stamp,
                    Err(error) => {
                        service.log_warn(&format!("Rejected web write: {error}"));
                        service.web_busy.set(false);
                        return;
                    }
                };
                match service.web_spool_name(&scope, id).await {
                    Ok(name) => *service.web_request.borrow_mut() = Some(WebRequest { scope, id, issued_at, name }),
                    Err(error) => {
                        service.log_warn(&format!("Web write target unavailable: {error}"));
                        service.finish_web_write(scope, id, issued_at, None, "Cannot load active spool");
                    }
                }
            })
            .is_err()
        {
            self.web_busy.set(false);
            return Err("Cannot start web write");
        }
        Ok(())
    }

    pub fn take_web_request(&self) -> Option<WebRequest> {
        self.web_request.borrow_mut().take()
    }

    async fn pending_web_stamp(&self, scope: &FilaManScope, id: u64) -> Result<String, String> {
        let settings = self.settings_for_scope(scope)?;
        let path = format!("/devices/spool-scanner/web-write/{id}");
        let result = self
            .api_request_with_settings(&settings, Method::Get, &path, None, ApiAuthentication::DeviceToken)
            .await?;
        web_protocol::pending_stamp(&result)
            .map(String::from)
            .ok_or_else(|| "No matching FilaMan write request".into())
    }

    pub async fn verify_web_write(&self, scope: &FilaManScope, id: u64, stamp: &str) -> Result<(), String> {
        if self.pending_web_stamp(scope, id).await? != stamp {
            return Err("FilaMan write request changed".into());
        }
        Ok(())
    }

    async fn web_spool_name(&self, scope: &FilaManScope, id: u64) -> Result<String, String> {
        let settings = self.settings_for_scope(scope)?;
        let item = self
            .api_request_with_settings(&settings, Method::Get, &format!("/spools/{id}"), None, ApiAuthentication::DeviceToken)
            .await?;
        let spool = cached_spool(&item)
            .filter(|s| s.spool_id == id && item.get("archived_at").is_none_or(Value::is_null))
            .ok_or("Invalid or archived spool")?;
        Ok(spool.details.map(|d| d.choice_label()).or(spool.name).unwrap_or_default())
    }

    pub fn finish_web_write(self: &Rc<Self>, scope: FilaManScope, id: u64, stamp: String, uid: Option<[u8; 7]>, error: &str) {
        let service = self.clone();
        let payload = web_protocol::report(uid, error);
        let spawner = self.framework.borrow().spawner;
        if spawner
            .spawn_heap(async move {
                let result = async {
                    service.verify_web_write(&scope, id, &stamp).await?;
                    let settings = service.settings_for_scope(&scope)?;
                    let response = service.api_post_with_settings(&settings, "/devices/rfid-result", &payload).await?;
                    if response.get("status").and_then(Value::as_str) != Some("ok") {
                        return Err(String::from("Unexpected FilaMan write acknowledgement"));
                    }
                    Ok(())
                }
                .await;
                if let Err(error) = result {
                    service.log_warn(&format!("Could not report web write: {error}"));
                }
                service.web_busy.set(false);
            })
            .is_err()
        {
            self.web_busy.set(false);
            self.log_warn("Could not start web write notification");
        }
    }
}
