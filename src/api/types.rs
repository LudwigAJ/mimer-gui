#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum DataMode {
    Mock,
    ApiDisconnected,
    ApiConnected,
}

impl DataMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mock => "MOCK",
            Self::ApiDisconnected => "API DISCONNECTED",
            Self::ApiConnected => "API CONNECTED",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ApiConfig {
    pub base_url: String,
    pub auth_mode: AuthMode,
    pub workspace_header_value: String,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:8080".to_owned(),
            auth_mode: AuthMode::NoneMock,
            workspace_header_value: "workspace-main".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMode {
    NoneMock,
    DevHeader,
    BearerTokenFuture,
}

impl AuthMode {
    pub const ALL: [Self; 3] = [Self::NoneMock, Self::DevHeader, Self::BearerTokenFuture];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoneMock => "none/mock",
            Self::DevHeader => "dev header",
            Self::BearerTokenFuture => "bearer token, future",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ApiConnectionStatus {
    DisconnectedMock,
    Disconnected,
    Connected,
}

impl ApiConnectionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DisconnectedMock => "DISCONNECTED / MOCK",
            Self::Disconnected => "DISCONNECTED",
            Self::Connected => "CONNECTED",
        }
    }
}
