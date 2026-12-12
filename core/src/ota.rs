use alloc::{format, rc::Rc, string::{String, ToString}};
use core::cell::{Cell, RefCell};

use framework::{
    framework::{Framework, OtaState},
    ota::{OtaObserver, OtaRequest, run_ota},
    utils::SpawnerHeapExt,
};
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::settings::{OTA_DOMAIN, OTA_PATH, OTA_TLS_CERTIFICATE, OTA_TOML_FILENAME};

const CHANNEL_KEY: &str = "ota_channel";

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

impl Channel {
    fn manifest(self) -> &'static str {
        match self {
            Self::Stable => OTA_TOML_FILENAME,
            Self::Beta => "ota-beta.toml",
        }
    }

    fn accepts(self, version: &Version) -> bool {
        version.build.is_empty() && match self {
            Self::Stable => version.pre.is_empty(),
            Self::Beta => version.pre.as_str().strip_prefix("beta.")
                .is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())),
        }
    }
}

#[derive(Serialize)]
pub struct Status {
    channel: Channel,
    current_version: &'static str,
    target_version: Option<String>,
    available: bool,
    busy: bool,
    status: String,
}

pub struct OtaService {
    framework: Rc<RefCell<Framework>>,
    channel: Cell<Channel>,
    checked: RefCell<Option<(Version, bool)>>,
    busy: Cell<bool>,
}

impl OtaService {
    pub fn new(framework: Rc<RefCell<Framework>>) -> Rc<Self> {
        let channel = framework.borrow().fetch(CHANNEL_KEY.into()).ok().flatten()
            .and_then(|value| serde_json::from_str(&value).ok()).unwrap_or_default();
        Rc::new(Self {
            framework,
            channel: Cell::new(channel),
            checked: RefCell::new(None),
            busy: Cell::new(false),
        })
    }

    pub fn channel(&self) -> Channel {
        self.channel.get()
    }

    pub fn status(&self) -> Status {
        let checked = self.checked.borrow();
        Status {
            channel: self.channel.get(),
            current_version: env!("CARGO_PKG_VERSION"),
            target_version: checked.as_ref().map(|(version, _)| version.to_string()),
            available: checked.as_ref().is_some_and(|(_, newer)| *newer),
            busy: self.is_busy(),
            status: self.framework.borrow().ota_state.as_ref().map(ToString::to_string).unwrap_or_default(),
        }
    }

    pub fn set_channel(&self, channel: Channel) -> Result<(), String> {
        if self.is_busy() {
            return Err("A firmware request is running".into());
        }
        if self.channel.get() == channel {
            return Ok(());
        }
        let value = serde_json::to_string(&channel).map_err(|error| error.to_string())?;
        self.framework.borrow().store(CHANNEL_KEY.into(), value)
            .map_err(|_| "Could not save the update channel")?;
        self.channel.set(channel);
        self.checked.borrow_mut().take();
        self.framework.borrow_mut().ota_state = None;
        Ok(())
    }

    pub fn check(self: &Rc<Self>) -> Result<(), String> {
        self.start(OtaRequest::CheckVersion, self.channel.get().manifest().into())
    }

    pub fn install(self: &Rc<Self>, expected: &str) -> Result<(), String> {
        let checked = self.checked.borrow();
        let (version, _) = checked.as_ref().filter(|(version, newer)| *newer && version.to_string() == expected)
            .ok_or("Check the selected channel and confirm the available version")?;
        let manifest = format!("releases/{version}.toml");
        drop(checked);
        self.start(OtaRequest::Update, manifest)
    }

    fn is_busy(&self) -> bool {
        self.busy.get() || matches!(self.framework.borrow().ota_state,
            Some(OtaState::Started | OtaState::InProgress(_) | OtaState::Completed(_)))
    }

    fn start(self: &Rc<Self>, request: OtaRequest, manifest: String) -> Result<(), String> {
        if self.is_busy() {
            return Err("A firmware request is running".into());
        }
        let spawner = self.framework.borrow().spawner;
        let service = self.clone();
        let channel = self.channel.get();
        self.busy.set(true);
        self.checked.borrow_mut().take();
        self.framework.borrow_mut().ota_state = Some(OtaState::Started);
        if spawner.spawn_heap(async move {
            let mut observer = Observer { service: service.clone(), channel, request };
            run_ota(OTA_DOMAIN, OTA_PATH, &manifest, env!("CARGO_PKG_VERSION"), OTA_TLS_CERTIFICATE,
                request, service.framework.clone(), &mut observer).await;
            if matches!(service.framework.borrow().ota_state, Some(OtaState::Started | OtaState::InProgress(_))) {
                service.framework.borrow_mut().notify_ota_failed("Firmware request ended before completion");
            }
            service.busy.set(false);
        }).is_err() {
            self.busy.set(false);
            self.framework.borrow_mut().ota_state = None;
            return Err("Could not start the firmware request".into());
        }
        Ok(())
    }
}

struct Observer {
    service: Rc<OtaService>,
    channel: Channel,
    request: OtaRequest,
}

impl OtaObserver for Observer {
    fn on_ota_start(&mut self) {
        self.service.framework.borrow_mut().notify_ota_start();
    }

    fn on_ota_status(&mut self, text: &str) {
        if self.request == OtaRequest::Update {
            self.service.framework.borrow_mut().notify_ota_status(text);
        }
    }

    fn on_ota_failed(&mut self, text: &str) {
        self.service.framework.borrow_mut().notify_ota_failed(text);
    }

    fn on_ota_completed(&mut self, text: &str) {
        if self.request == OtaRequest::Update && text.contains("flashed successfully") {
            self.service.framework.borrow_mut().notify_ota_completed(text);
        }
    }

    fn on_ota_version_available(&mut self, version: &str, newer: bool) {
        if self.request == OtaRequest::Update && newer {
            return;
        }
        if self.request == OtaRequest::CheckVersion {
            if let Ok(parsed) = Version::parse(version) {
                if self.channel.accepts(&parsed) {
                    *self.service.checked.borrow_mut() = Some((parsed, newer));
                    self.service.framework.borrow_mut().notify_ota_version_available(version, newer);
                    return;
                }
            }
        }
        self.on_ota_failed("Firmware version does not match the requested update");
    }
}
