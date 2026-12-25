use super::*;

impl FilaManService {
    pub async fn label_api(&self, scope: &FilaManScope, route: &str, body: Option<&Value>) -> Result<Value, String> {
        let settings = self.settings_for_scope(scope)?;
        if self.is_offline() {
            return Err("Offline".into());
        }
        let path = format!("/label-printer/{route}");
        let result = with_timeout(Duration::from_secs(if body.is_some() { 40 } else { 15 }), async {
            match body {
                Some(job) => self.api_post_with_settings(&settings, &path, job).await,
                None => {
                    self.api_request_with_settings(&settings, Method::Get, &path, None, ApiAuthentication::DeviceToken)
                        .await
                }
            }
        })
        .await
        .map_err(|_| String::from("Timeout"))?;
        self.settings_for_scope(scope)?;
        result
    }
}
