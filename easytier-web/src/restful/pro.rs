use axum::extract::Path;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router, extract::State};
use axum_login::AuthUser;
use easytier::common::config::{RoutePolicyConfig, RoutePolicyMode, ipv4_matches_pattern};
use easytier::launcher::NetworkConfig;
use easytier::rpc_service::remote_client::RemoteClientManager;
use serde::{Deserialize, Serialize};
use sqlx::Row;

use super::users::AuthSession;
use super::{AppState, AppStateInner, HttpHandleError, other_error};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DeviceMetadataDto {
    pub device_id: String,
    pub alias: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateMetadataReq {
    pub alias: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRoutePolicyReq {
    pub priority: Option<i32>,
    pub src: Option<String>,
    pub dst: Option<String>,
    pub mode: Option<String>,
    pub via: Option<Vec<String>>,
    pub fallback: Option<bool>,
    pub max_loss_pct: Option<f64>,
    pub enabled: Option<bool>,
    pub protect_relay: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutePolicyDto {
    #[serde(default)]
    pub id: i64,
    #[serde(default = "default_priority")]
    pub priority: i32,
    pub src: String,
    pub dst: String,
    pub mode: String, // "prefer_path" | "best_quality" | "default"
    #[serde(default)]
    pub via: Vec<String>,
    #[serde(default = "default_true")]
    pub fallback: bool,
    #[serde(default = "default_max_loss")]
    pub max_loss_pct: f32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub protect_relay: bool,
}

fn default_priority() -> i32 {
    100
}
fn default_true() -> bool {
    true
}
fn default_max_loss() -> f32 {
    20.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkTemplateDto {
    pub network_name: String,
    pub network_secret: String,
    #[serde(default = "default_net_len")]
    pub network_length: i32,
    #[serde(default)]
    pub peer_urls: Vec<String>,
    #[serde(default)]
    pub listener_urls: Vec<String>,
    #[serde(default = "default_true")]
    pub latency_first: bool,
    #[serde(default = "default_true")]
    pub multi_thread: bool,
    #[serde(default = "default_true")]
    pub bind_device: bool,
    #[serde(default)]
    pub enable_kcp_proxy: bool,
    #[serde(default)]
    pub disable_relay_data: bool,
}

fn default_net_len() -> i32 {
    16
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinTemplateReq {
    pub virtual_ipv4: String,
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub disable_relay_data: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProMachineOverview {
    pub device_id: String,
    pub hostname: String,
    pub version: String,
    pub real_ip: String,
    pub client_url: String,
    pub location: Option<crate::client_manager::session::Location>,
    pub alias: String,
    pub tags: Vec<String>,
    pub virtual_ipv4: String,
    pub network_length: i32,
    pub instance_id: Option<String>,
    pub running: bool,
    pub disable_relay_data: bool,
    pub relay_peer_whitelist: Vec<String>,
    pub proxy_cidrs: Vec<String>,
    pub nat_type: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub peer_count: usize,
    pub last_online: String,
    pub stats_updated_at: Option<String>,
    pub stats_stale: bool,
}

pub struct ProApi;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, extract::FromRequest, http::Request};
    use easytier::{common::config::ConfigSource, rpc_service::remote_client::Storage};
    use std::sync::Arc;

    #[derive(Clone)]
    struct SlowOverviewClient {
        calls: Arc<std::sync::atomic::AtomicUsize>,
        blocked: Arc<std::sync::atomic::AtomicBool>,
        addressed_instance: uuid::Uuid,
    }

    #[async_trait::async_trait]
    impl easytier::proto::api::manage::WebClientService for SlowOverviewClient {
        type Controller = easytier::proto::rpc_types::controller::BaseController;

        async fn collect_network_info(
            &self,
            _: Self::Controller,
            req: easytier::proto::api::manage::CollectNetworkInfoRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::CollectNetworkInfoResponse,
        > {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if self.blocked.load(std::sync::atomic::Ordering::Relaxed) {
                return std::future::pending().await;
            }
            Ok(easytier::proto::api::manage::CollectNetworkInfoResponse {
                info: Some(
                    easytier::proto::api::manage::NetworkInstanceRunningInfoMap {
                        map: req
                            .inst_ids
                            .into_iter()
                            .map(|id| {
                                let id: uuid::Uuid = id.into();
                                (
                                    id.to_string(),
                                    easytier::proto::api::manage::NetworkInstanceRunningInfo {
                                        running: true,
                                        my_node_info: (id == self.addressed_instance).then(|| {
                                            easytier::proto::api::manage::MyNodeInfo {
                                                virtual_ipv4: Some("10.42.0.1/24".parse().unwrap()),
                                                ..Default::default()
                                            }
                                        }),
                                        ..Default::default()
                                    },
                                )
                            })
                            .collect(),
                    },
                ),
            })
        }
        async fn validate_config(
            &self,
            _: Self::Controller,
            _: easytier::proto::api::manage::ValidateConfigRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::ValidateConfigResponse,
        > {
            Ok(Default::default())
        }
        async fn run_network_instance(
            &self,
            _: Self::Controller,
            _: easytier::proto::api::manage::RunNetworkInstanceRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::RunNetworkInstanceResponse,
        > {
            Ok(Default::default())
        }
        async fn retain_network_instance(
            &self,
            _: Self::Controller,
            _: easytier::proto::api::manage::RetainNetworkInstanceRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::RetainNetworkInstanceResponse,
        > {
            Ok(Default::default())
        }
        async fn list_network_instance(
            &self,
            _: Self::Controller,
            _: easytier::proto::api::manage::ListNetworkInstanceRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::ListNetworkInstanceResponse,
        > {
            Ok(Default::default())
        }
        async fn delete_network_instance(
            &self,
            _: Self::Controller,
            _: easytier::proto::api::manage::DeleteNetworkInstanceRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::DeleteNetworkInstanceResponse,
        > {
            Ok(Default::default())
        }
        async fn get_network_instance_config(
            &self,
            _: Self::Controller,
            _: easytier::proto::api::manage::GetNetworkInstanceConfigRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::GetNetworkInstanceConfigResponse,
        > {
            Ok(Default::default())
        }
        async fn list_network_instance_meta(
            &self,
            _: Self::Controller,
            _: easytier::proto::api::manage::ListNetworkInstanceMetaRequest,
        ) -> easytier::proto::rpc_types::error::Result<
            easytier::proto::api::manage::ListNetworkInstanceMetaResponse,
        > {
            Ok(Default::default())
        }
    }

    #[tokio::test]
    async fn pro_overview_does_not_wait_for_slow_devices_or_share_users() {
        use easytier::proto::{
            api::manage::WebClientServiceServer,
            rpc_impl::bidirect::BidirectRpcManager,
            rpc_types::controller::BaseController,
            web::{HeartbeatRequest, WebServerService, WebServerServiceClientFactory},
        };
        use easytier::tunnel::{
            TunnelConnector,
            ring::{RingTunnelConnector, RingTunnelListener},
        };
        use std::time::Duration;
        let db = crate::db::Db::memory_db().await;
        let user = db.auto_create_user("overview-test").await.unwrap();
        let other = db.auto_create_user("overview-other").await.unwrap();
        let machine = uuid::Uuid::new_v4();
        let placeholder = uuid::Uuid::from_u128(1);
        let instance = uuid::Uuid::from_u128(2);
        let mut mgr = crate::client_manager::ClientManager::new(
            db.clone(),
            None,
            Arc::new(crate::FeatureFlags::default()),
            Arc::new(crate::webhook::WebhookConfig::new(
                None, None, None, None, None,
            )),
        );
        let url: url::Url = format!("ring://{}", uuid::Uuid::new_v4()).parse().unwrap();
        mgr.add_listener(RingTunnelListener::new(url.clone()))
            .await
            .unwrap();
        let mgr = Arc::new(mgr);
        let client = BidirectRpcManager::new();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let blocked = Arc::new(std::sync::atomic::AtomicBool::new(true));
        client.rpc_server().registry().register(
            WebClientServiceServer::new(SlowOverviewClient {
                calls: calls.clone(),
                blocked: blocked.clone(),
                addressed_instance: instance,
            }),
            "",
        );
        client.run_with_tunnel(RingTunnelConnector::new(url).connect().await.unwrap());
        let rpc = client
            .rpc_client()
            .scoped_client::<WebServerServiceClientFactory<BaseController>>(1, 1, "".into());
        rpc.heartbeat(
            BaseController::default(),
            HeartbeatRequest {
                machine_id: Some(machine.into()),
                user_token: "overview-test".into(),
                hostname: "slow-device".into(),
                report_time: chrono::Local::now().to_rfc3339(),
                running_network_instances: vec![placeholder.into(), instance.into()],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let cold = tokio::time::timeout(
            Duration::from_millis(500),
            ProApi::build_overview(&mgr, user.id),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(cold.len(), 1);
        assert!(cold[0].running);
        assert!(cold[0].stats_stale);
        assert!(cold[0].stats_updated_at.is_none());
        tokio::time::timeout(Duration::from_secs(3), async {
            while calls.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let started = std::time::Instant::now();
        let mut requests = tokio::task::JoinSet::new();
        for _ in 0..20 {
            let mgr = mgr.clone();
            requests.spawn(async move { ProApi::build_overview(&mgr, user.id).await.unwrap() });
        }
        tokio::time::timeout(Duration::from_secs(1), async {
            while let Some(result) = requests.join_next().await {
                assert_eq!(result.unwrap().len(), 1);
            }
        })
        .await
        .unwrap();
        println!(
            "20 concurrent overview reads with a blocked device RPC: {:?}",
            started.elapsed()
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert!(
            ProApi::build_overview(&mgr, other.id)
                .await
                .unwrap()
                .is_empty()
        );
        blocked.store(false, std::sync::atomic::Ordering::Relaxed);
        tokio::time::timeout(Duration::from_secs(7), async {
            loop {
                let rows = ProApi::build_overview(&mgr, user.id).await.unwrap();
                if !rows[0].stats_stale {
                    assert!(rows[0].stats_updated_at.is_some());
                    assert!(rows[0].running);
                    assert!(rows[0].instance_id.is_none());
                    assert_eq!(rows[0].virtual_ipv4, "10.42.0.1");
                    assert_eq!(rows[0].network_length, 24);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        db.insert_or_update_user_network_config(
            (user.id, machine),
            instance,
            NetworkConfig {
                instance_id: Some(instance.to_string()),
                virtual_ipv4: Some("10.42.0.1".into()),
                ..Default::default()
            },
            ConfigSource::User,
        )
        .await
        .unwrap();
        db.insert_or_update_user_network_config(
            (user.id, machine),
            placeholder,
            NetworkConfig {
                dhcp: Some(true),
                ..Default::default()
            },
            ConfigSource::User,
        )
        .await
        .unwrap();
        assert_eq!(
            ProApi::build_overview(&mgr, user.id).await.unwrap()[0].instance_id,
            Some(instance.to_string())
        );
        // A local stop must be visible immediately, even before the next heartbeat.
        db.update_network_config_state((user.id, machine), placeholder, true)
            .await
            .unwrap();
        db.update_network_config_state((user.id, machine), instance, true)
            .await
            .unwrap();
        assert!(!ProApi::build_overview(&mgr, user.id).await.unwrap()[0].running);
    }

    #[tokio::test]
    async fn pro_policy_toggle_accepts_partial_json() {
        let request = Request::builder()
            .header("content-type", "application/json")
            .body(Body::from(r#"{"enabled":false}"#))
            .unwrap();
        let Json(update) = Json::<UpdateRoutePolicyReq>::from_request(request, &())
            .await
            .unwrap();
        assert_eq!(update.enabled, Some(false));
        assert!(update.src.is_none());
        assert!(update.via.is_none());
        assert!(update.protect_relay.is_none());
        let clear: UpdateRoutePolicyReq =
            serde_json::from_str(r#"{"via":[],"fallback":false}"#).unwrap();
        assert_eq!(clear.via, Some(vec![]));
        assert_eq!(clear.fallback, Some(false));
    }

    #[tokio::test]
    async fn pro_relay_failover_sync_preserves_primary_order_in_both_directions() {
        let db = crate::db::Db::memory_db().await;
        let user_id = db.auto_create_user("failover-test").await.unwrap().id;
        let ips = ["10.42.0.1", "10.42.0.4", "10.42.0.2", "10.42.0.3"];
        let via = ips[2..].iter().map(|ip| ip.to_string()).collect::<Vec<_>>();
        let mut instances = Vec::new();
        for ip in ips {
            let device = uuid::Uuid::new_v4();
            let instance = uuid::Uuid::new_v4();
            let cfg = NetworkConfig {
                instance_id: Some(instance.to_string()),
                virtual_ipv4: Some(ip.into()),
                network_name: Some("test-failover".into()),
                network_secret: Some("test-failover-secret".into()),
                ..Default::default()
            };
            db.insert_or_update_user_network_config(
                (user_id, device),
                instance,
                cfg,
                ConfigSource::User,
            )
            .await
            .unwrap();
            db.update_network_config_state((user_id, device), instance, true)
                .await
                .unwrap();
            instances.push((device, instance));
        }
        let pool = db.inner();
        ProApi::validate_failover(&pool, user_id, None, ips[0], ips[1], &via)
            .await
            .unwrap();
        assert!(
            ProApi::validate_failover(
                &pool,
                user_id,
                None,
                ips[0],
                ips[1],
                &[via[0].clone(), via[0].clone()]
            )
            .await
            .is_err()
        );
        let id = sqlx::query("INSERT INTO route_policies (user_id, src, dst, mode, via, fallback, created_at) VALUES (?, ?, ?, 'relay_failover', ?, 0, 'test')")
            .bind(user_id).bind(ips[0]).bind(ips[1]).bind(serde_json::to_string(&via).unwrap())
            .execute(&pool).await.unwrap().last_insert_rowid();
        assert!(
            ProApi::validate_failover(&pool, user_id, None, ips[1], ips[0], &via)
                .await
                .is_err()
        );
        ProApi::validate_failover(&pool, user_id, Some(id), ips[0], ips[1], &via)
            .await
            .unwrap();
        let manager = crate::client_manager::ClientManager::new(
            db,
            None,
            Arc::new(crate::FeatureFlags::default()),
            Arc::new(crate::webhook::WebhookConfig::new(
                None, None, None, None, None,
            )),
        );
        ProApi::sync_policies_to_devices(&manager, user_id)
            .await
            .unwrap();
        for (index, (device, instance)) in instances.iter().enumerate() {
            let row = sqlx::query("SELECT network_config, disabled FROM user_running_network_configs WHERE user_id = ? AND device_id = ? AND network_instance_id = ?")
                .bind(user_id).bind(device.to_string()).bind(instance.to_string()).fetch_one(&pool).await.unwrap();
            assert!(row.get::<bool, _>(1));
            let cfg: NetworkConfig = serde_json::from_str(row.get(0)).unwrap();
            let policies: Vec<RoutePolicyConfig> =
                serde_json::from_str(cfg.route_policies_json.as_deref().unwrap()).unwrap();
            assert_eq!(policies.len(), 2);
            assert_eq!((&*policies[0].src, &*policies[1].src), (ips[0], ips[1]));
            for policy in policies {
                let key = policy.failover_endpoints().unwrap();
                assert_eq!(
                    key[2..].iter().map(ToString::to_string).collect::<Vec<_>>(),
                    via
                );
                assert!(!policy.fallback);
            }
            assert_eq!(
                cfg.relay_peer_whitelist,
                if index >= 2 {
                    vec![ips[0], ips[1]]
                } else {
                    vec![]
                }
            );
        }
    }

    #[tokio::test]
    async fn pro_policy_sync_preserves_stopped_configs_and_distributes_reverse_path() {
        let db = crate::db::Db::memory_db().await;
        let user_id = db.auto_create_user("pro-test").await.unwrap().id;
        let mut instances = Vec::new();
        for index in 1..=4 {
            let device_id = uuid::Uuid::new_v4();
            let instance_id = uuid::Uuid::new_v4();
            let cfg = NetworkConfig {
                instance_id: if index == 1 {
                    None
                } else {
                    Some(instance_id.to_string())
                },
                virtual_ipv4: Some(format!("10.42.0.{index}")),
                network_name: Some("preserved-network".into()),
                network_secret: Some("preserved-secret".into()),
                ..Default::default()
            };
            db.insert_or_update_user_network_config(
                (user_id, device_id),
                instance_id,
                cfg,
                ConfigSource::User,
            )
            .await
            .unwrap();
            db.update_network_config_state((user_id, device_id), instance_id, true)
                .await
                .unwrap();
            instances.push((device_id, instance_id));
        }
        sqlx::query("INSERT INTO route_policies (user_id, src, dst, mode, via, created_at) VALUES (?, '10.42.0.1', '10.42.0.4', 'prefer_path', '[\"10.42.0.2\",\"10.42.0.3\"]', 'test')")
            .bind(user_id).execute(&db.inner()).await.unwrap();
        let manager = crate::client_manager::ClientManager::new(
            db.clone(),
            None,
            Arc::new(crate::FeatureFlags::default()),
            Arc::new(crate::webhook::WebhookConfig::new(
                None, None, None, None, None,
            )),
        );
        ProApi::sync_policies_to_devices(&manager, user_id)
            .await
            .unwrap();
        for (index, (device_id, instance_id)) in instances.iter().enumerate() {
            let row = sqlx::query("SELECT network_config, disabled FROM user_running_network_configs WHERE user_id = ? AND device_id = ? AND network_instance_id = ?")
                .bind(user_id).bind(device_id.to_string()).bind(instance_id.to_string())
                .fetch_one(&db.inner()).await.unwrap();
            assert!(row.get::<bool, _>(1));
            let cfg: NetworkConfig = serde_json::from_str(&row.get::<String, _>(0)).unwrap();
            assert_eq!(cfg.instance_id, Some(instance_id.to_string()));
            assert_eq!(cfg.network_name.as_deref(), Some("preserved-network"));
            assert_eq!(cfg.network_secret.as_deref(), Some("preserved-secret"));
            let policies: Vec<RoutePolicyConfig> =
                serde_json::from_str(cfg.route_policies_json.as_deref().unwrap()).unwrap();
            if index == 0 {
                assert_eq!(policies.len(), 1);
                assert_eq!(policies[0].src, "10.42.0.1");
            } else if index == 3 {
                assert_eq!(policies.len(), 1);
                assert_eq!(policies[0].src, "10.42.0.4");
                assert_eq!(policies[0].via, ["10.42.0.3", "10.42.0.2"]);
            } else {
                assert_eq!(policies.len(), 2);
                assert_eq!(cfg.relay_peer_whitelist, ["10.42.0.1", "10.42.0.4"]);
            }
        }
    }
}

impl ProApi {
    fn failover_relays(src: &str, dst: &str, via: &[String]) -> Option<[std::net::Ipv4Addr; 2]> {
        let [primary, backup] = via else { return None };
        let relays = [primary.parse().ok()?, backup.parse().ok()?];
        RoutePolicyConfig {
            src: src.into(),
            dst: dst.into(),
            mode: RoutePolicyMode::PreferPath,
            via: vec![],
            fallback: false,
            max_loss_pct: 0.0,
            relay_failover: Some(relays),
        }
        .failover_endpoints()?;
        Some(relays)
    }

    fn same_failover_network<'a>(
        configs: impl IntoIterator<Item = &'a NetworkConfig>,
        addresses: [&str; 4],
    ) -> bool {
        let mut members = [None; 4];
        for cfg in configs {
            if let Some(index) = addresses
                .iter()
                .position(|ip| Some(*ip) == cfg.virtual_ipv4.as_deref())
            {
                let (Some(name), Some(secret)) = (&cfg.network_name, &cfg.network_secret) else {
                    return false;
                };
                // An address shared between managed instances is ambiguous.
                if members[index].replace((name, secret)).is_some() {
                    return false;
                }
            }
        }
        members[0].is_some() && members.iter().all(|member| *member == members[0])
    }

    async fn validate_failover(
        pool: &sqlx::SqlitePool,
        user_id: i32,
        policy_id: Option<i64>,
        src: &str,
        dst: &str,
        via: &[String],
    ) -> Result<(), HttpHandleError> {
        let bad = |message| (StatusCode::BAD_REQUEST, other_error(message).into());
        if Self::failover_relays(src, dst, via).is_none() {
            return Err(bad(
                "Relay failover requires four distinct IPv4 addresses: source, destination, primary and backup",
            ));
        }
        let configs = sqlx::query_scalar::<_, String>(
            "SELECT network_config FROM user_running_network_configs WHERE user_id = ?",
        )
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(Self::err_internal)?;
        let configs = configs
            .iter()
            .filter_map(|json| serde_json::from_str::<NetworkConfig>(json).ok())
            .collect::<Vec<_>>();
        if !Self::same_failover_network(&configs, [src, dst, &via[0], &via[1]]) {
            return Err(bad(
                "Select four unambiguous managed IPv4 addresses in the same EasyTier network",
            ));
        }
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM route_policies WHERE user_id = ? AND mode = 'relay_failover'
             AND id != ? AND ((src = ? AND dst = ?) OR (src = ? AND dst = ?))",
        )
        .bind(user_id)
        .bind(policy_id.unwrap_or(0))
        .bind(src)
        .bind(dst)
        .bind(dst)
        .bind(src)
        .fetch_one(pool)
        .await
        .map_err(Self::err_internal)?;
        if count != 0 {
            return Err(bad(
                "A relay failover policy already covers this pair of endpoints",
            ));
        }
        Ok(())
    }

    fn get_user_id(auth_session: &AuthSession) -> Result<i32, HttpHandleError> {
        auth_session
            .user
            .as_ref()
            .map(|u| u.id())
            .ok_or_else(|| (StatusCode::UNAUTHORIZED, other_error("Unauthorized").into()))
    }

    fn err_internal<E: std::fmt::Display>(e: E) -> HttpHandleError {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            other_error(e.to_string()).into(),
        )
    }

    fn extract_clean_ip(s: &str) -> String {
        let without_scheme = if let Some(idx) = s.find("://") {
            &s[idx + 3..]
        } else {
            s
        };

        if let Some(stripped) = without_scheme.strip_prefix('[') {
            if let Some(end) = stripped.find(']') {
                return stripped[..end].to_string();
            }
        }

        let without_path = without_scheme.split('/').next().unwrap_or(without_scheme);

        if without_path.matches('.').count() == 3 {
            if let Some(idx) = without_path.find(':') {
                return without_path[..idx].to_string();
            }
            return without_path.to_string();
        }

        if without_path.matches(':').count() >= 2 {
            if without_path.parse::<std::net::IpAddr>().is_ok() {
                return without_path.to_string();
            }
            if let Some((ip_part, port_part)) = without_path.rsplit_once(':') {
                if port_part.chars().all(|c| c.is_ascii_digit())
                    && ip_part.parse::<std::net::IpAddr>().is_ok()
                {
                    return ip_part.to_string();
                }
            }
            return without_path.to_string();
        }

        without_path.to_string()
    }

    fn select_best_public_ip(stun_ips: &[String], fallback_ip: &str) -> String {
        for ip_str in stun_ips {
            if let Ok(std::net::IpAddr::V4(ipv4)) = ip_str.parse() {
                if !crate::client_manager::ClientManager::is_ip_private(std::net::IpAddr::V4(ipv4))
                {
                    return ipv4.to_string();
                }
            }
        }
        for ip_str in stun_ips {
            if let Ok(std::net::IpAddr::V6(ipv6)) = ip_str.parse() {
                if !crate::client_manager::ClientManager::is_ip_private(std::net::IpAddr::V6(ipv6))
                {
                    return ipv6.to_string();
                }
            }
        }
        fallback_ip.to_string()
    }

    async fn handle_overview(
        auth_session: AuthSession,
        State(client_mgr): AppState,
    ) -> Result<Json<Vec<ProMachineOverview>>, HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        Self::build_overview(&client_mgr, user_id).await.map(Json)
    }

    async fn build_overview(
        client_mgr: &AppStateInner,
        user_id: i32,
    ) -> Result<Vec<ProMachineOverview>, HttpHandleError> {
        let pool = client_mgr.db().inner();

        // Load metadata map
        let meta_rows =
            sqlx::query("SELECT device_id, alias, tags FROM device_metadata WHERE user_id = ?")
                .bind(user_id)
                .fetch_all(&pool)
                .await
                .map_err(Self::err_internal)?;

        let mut meta_map = std::collections::HashMap::<String, (String, Vec<String>)>::new();
        for r in meta_rows {
            let dev_id: String = r.get(0);
            let alias: String = r.get(1);
            let tags_str: String = r.get(2);
            let tags: Vec<String> = serde_json::from_str(&tags_str).unwrap_or_default();
            meta_map.insert(dev_id, (alias, tags));
        }

        // Load saved configs map by device_id
        let cfg_rows = sqlx::query(
            "SELECT device_id, network_instance_id, network_config, disabled FROM user_running_network_configs WHERE user_id = ? ORDER BY disabled ASC, network_instance_id ASC",
        )
        .bind(user_id)
        .fetch_all(&pool)
        .await
        .map_err(Self::err_internal)?;

        let mut cfg_map =
            std::collections::HashMap::<String, Vec<(String, NetworkConfig, bool)>>::new();
        for r in cfg_rows {
            let dev_id: String = r.get(0);
            let inst_id: String = r.get(1);
            let cfg_str: String = r.get(2);
            let disabled: i32 = r.get(3);
            if let Ok(cfg) = serde_json::from_str::<NetworkConfig>(&cfg_str) {
                cfg_map
                    .entry(dev_id)
                    .or_default()
                    .push((inst_id, cfg, disabled == 0));
            }
        }

        let client_urls = client_mgr.list_machine_by_user_id(user_id).await;
        let meta_map = std::sync::Arc::new(meta_map);
        let cfg_map = std::sync::Arc::new(cfg_map);
        let mut set = tokio::task::JoinSet::new();
        for client_url in client_urls {
            let client_mgr = client_mgr.clone();
            let meta_map = meta_map.clone();
            let cfg_map = cfg_map.clone();
            set.spawn(async move {
                let session = client_mgr.get_heartbeat_requests(&client_url).await?;
                let dev_uuid_proto = session.machine_id?;
                let dev_uuid: uuid::Uuid = dev_uuid_proto.into();
                let dev_id = dev_uuid.to_string();
                let live_session = client_mgr.get_session_by_machine_id(user_id, &dev_uuid)?;
                let snapshot = live_session.overview_snapshot();
                let running_ids = session
                    .running_network_instances
                    .iter()
                    .map(|id| Into::<uuid::Uuid>::into(*id).to_string())
                    .collect::<std::collections::BTreeSet<_>>();
                let has_running_address = |id: &str| {
                    running_ids.contains(id)
                        && snapshot
                            .instances
                            .get(id)
                            .is_some_and(|s| s.running && s.virtual_ipv4.is_some())
                };
                let selected_config = cfg_map.get(&dev_id).and_then(|configs| {
                    configs.iter().min_by_key(|(id, cfg, enabled)| {
                        let has_address = has_running_address(id)
                            || cfg.virtual_ipv4.as_ref().is_some_and(|ip| !ip.is_empty());
                        (!enabled, !running_ids.contains(id), !has_address)
                    })
                });

                let (alias, tags) = meta_map.get(&dev_id).cloned().unwrap_or_default();
                let (
                    inst_id,
                    virtual_ipv4,
                    network_length,
                    disable_relay_data,
                    relay_peer_whitelist,
                    proxy_cidrs,
                    enabled,
                ) = if let Some((iid, cfg, is_enabled)) = selected_config {
                    (
                        Some(iid.clone()),
                        cfg.virtual_ipv4.clone().unwrap_or_default(),
                        cfg.network_length.unwrap_or(16),
                        cfg.disable_relay_data.unwrap_or(false),
                        cfg.relay_peer_whitelist.clone(),
                        cfg.proxy_cidrs.clone(),
                        *is_enabled,
                    )
                } else {
                    (None, String::new(), 16, false, vec![], vec![], false)
                };

                let selected_id = inst_id.as_ref().or_else(|| {
                    running_ids
                        .iter()
                        .find(|id| has_running_address(id))
                        .or_else(|| running_ids.first())
                });
                // Running membership follows the latest heartbeat, never an old cached RPC.
                let mut is_running = selected_id.is_some_and(|id| running_ids.contains(id))
                    && (inst_id.is_none() || enabled);
                let stats = selected_id
                    .filter(|id| running_ids.contains(*id))
                    .and_then(|id| snapshot.instances.get(id));
                let stats_stale = snapshot.is_stale() || stats.is_none();
                if !stats_stale {
                    is_running &= stats.is_some_and(|stats| stats.running);
                }
                let stats_updated_at = stats.and(snapshot.updated_at.clone());
                let stats = stats.cloned().unwrap_or_default();
                let (virtual_ipv4, network_length) = stats
                    .virtual_ipv4
                    .filter(|_| is_running && (!stats_stale || virtual_ipv4.is_empty()))
                    .map_or((virtual_ipv4, network_length), |(addr, prefix)| {
                        (addr.to_string(), prefix as i32)
                    });

                let fallback_ip = Self::extract_clean_ip(&client_url.to_string());
                let real_ip = Self::select_best_public_ip(&stats.public_ips, &fallback_ip);
                let location = client_mgr
                    .lookup_ip_str_location(&real_ip)
                    .or_else(|| client_mgr.lookup_ip_str_location(&fallback_ip));

                Some(ProMachineOverview {
                    device_id: dev_id,
                    hostname: session.hostname,
                    version: session.easytier_version,
                    real_ip,
                    client_url: client_url.to_string(),
                    location,
                    alias,
                    tags,
                    virtual_ipv4,
                    network_length,
                    instance_id: inst_id,
                    running: is_running,
                    disable_relay_data,
                    relay_peer_whitelist,
                    proxy_cidrs,
                    nat_type: stats.nat_type,
                    rx_bytes: stats.rx_bytes,
                    tx_bytes: stats.tx_bytes,
                    peer_count: stats.peer_count,
                    last_online: session.report_time,
                    stats_updated_at,
                    stats_stale,
                })
            });
        }

        let mut out = Vec::new();
        while let Some(res) = set.join_next().await {
            if let Ok(Some(item)) = res {
                out.push(item);
            }
        }

        out.sort_by(|a, b| a.device_id.cmp(&b.device_id));
        Ok(out)
    }

    async fn handle_update_metadata(
        auth_session: AuthSession,
        State(client_mgr): AppState,
        Path(machine_id): Path<String>,
        Json(payload): Json<UpdateMetadataReq>,
    ) -> Result<(), HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();
        let tags_json = serde_json::to_string(&payload.tags).unwrap_or_else(|_| "[]".into());
        sqlx::query(
            r#"
            INSERT INTO device_metadata (user_id, device_id, alias, tags)
            VALUES (?, ?, ?, ?)
            ON CONFLICT(user_id, device_id) DO UPDATE SET alias = excluded.alias, tags = excluded.tags
            "#,
        )
        .bind(user_id)
        .bind(machine_id)
        .bind(payload.alias)
        .bind(tags_json)
        .execute(&pool)
        .await
        .map_err(Self::err_internal)?;
        Ok(())
    }

    async fn load_policies_for_user(
        pool: &sqlx::SqlitePool,
        user_id: i32,
    ) -> Result<Vec<RoutePolicyDto>, HttpHandleError> {
        let rows = sqlx::query(
            "SELECT id, priority, src, dst, mode, via, fallback, max_loss_pct, enabled, protect_relay FROM route_policies WHERE user_id = ? ORDER BY priority ASC, id ASC",
        )
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(Self::err_internal)?;

        let mut list = Vec::new();
        for r in rows {
            let via_str: String = r.get(5);
            list.push(RoutePolicyDto {
                id: r.get(0),
                priority: r.get(1),
                src: r.get(2),
                dst: r.get(3),
                mode: r.get(4),
                via: serde_json::from_str(&via_str).unwrap_or_default(),
                fallback: r.get::<i32, _>(6) != 0,
                max_loss_pct: r.get(7),
                enabled: r.get::<i32, _>(8) != 0,
                protect_relay: r.get::<i32, _>(9) != 0,
            });
        }
        Ok(list)
    }

    async fn sync_policies_to_devices(
        client_mgr: &crate::client_manager::ClientManager,
        user_id: i32,
    ) -> Result<(), HttpHandleError> {
        let pool = client_mgr.db().inner();
        let policies = Self::load_policies_for_user(&pool, user_id).await?;

        let cfg_rows = sqlx::query(
            "SELECT device_id, network_instance_id, network_config, disabled FROM user_running_network_configs WHERE user_id = ?",
        )
        .bind(user_id)
        .fetch_all(&pool)
        .await
        .map_err(Self::err_internal)?;

        let configs = cfg_rows
            .iter()
            .filter_map(|row| serde_json::from_str::<NetworkConfig>(row.get::<&str, _>(2)).ok())
            .collect::<Vec<_>>();
        let failover_groups = policies
            .iter()
            .filter(|p| p.enabled && p.mode == "relay_failover")
            .filter_map(|p| {
                let relays = Self::failover_relays(&p.src, &p.dst, &p.via)?;
                Self::same_failover_network(&configs, [&p.src, &p.dst, &p.via[0], &p.via[1]])
                    .then_some((p.id, relays))
            })
            .collect::<std::collections::HashMap<_, _>>();

        for r in cfg_rows {
            let dev_id_str: String = r.get(0);
            let inst_id_str: String = r.get(1);
            let cfg_str: String = r.get(2);
            let disabled: bool = r.get(3);
            let Ok(mut cfg) = serde_json::from_str::<NetworkConfig>(&cfg_str) else {
                continue;
            };
            let original_cfg = cfg.clone();
            let Ok(dev_uuid) = dev_id_str.parse::<uuid::Uuid>() else {
                continue;
            };
            let Ok(inst_uuid) = inst_id_str.parse::<uuid::Uuid>() else {
                continue;
            };
            // The row identifies the existing instance even for older configs
            // that omitted instance_id. Never create a new instance during sync.
            cfg.instance_id = Some(inst_uuid.to_string());

            let node_ip = cfg
                .virtual_ipv4
                .as_deref()
                .and_then(|s| s.parse::<std::net::Ipv4Addr>().ok());

            let mut device_policies: Vec<RoutePolicyConfig> = Vec::new();
            let mut relay_whitelist: Vec<String> = Vec::new();

            if let Some(ip) = node_ip {
                for p in policies.iter().filter(|p| p.enabled) {
                    if p.mode == "relay_failover" {
                        let Some(relays) = failover_groups.get(&p.id).copied() else {
                            continue;
                        };
                        let is_relay = relays.contains(&ip);
                        for (src, dst) in [(&p.src, &p.dst), (&p.dst, &p.src)] {
                            if is_relay
                                || ipv4_matches_pattern(ip, src)
                                || ipv4_matches_pattern(ip, dst)
                            {
                                device_policies.push(RoutePolicyConfig {
                                    src: src.clone(),
                                    dst: dst.clone(),
                                    mode: RoutePolicyMode::PreferPath,
                                    via: vec![],
                                    fallback: p.fallback,
                                    max_loss_pct: 0.0,
                                    relay_failover: Some(relays),
                                });
                            }
                        }
                        if is_relay && p.protect_relay {
                            for endpoint in [&p.src, &p.dst] {
                                if !relay_whitelist.contains(endpoint) {
                                    relay_whitelist.push(endpoint.clone());
                                }
                            }
                        }
                        continue;
                    }
                    let mode = match p.mode.as_str() {
                        "prefer_path" => RoutePolicyMode::PreferPath,
                        "best_quality" => RoutePolicyMode::BestQuality,
                        _ => RoutePolicyMode::Default,
                    };

                    let is_path_relay = p.mode == "prefer_path"
                        && p.via.iter().any(|v| ipv4_matches_pattern(ip, v));
                    if ipv4_matches_pattern(ip, &p.src) || is_path_relay {
                        device_policies.push(RoutePolicyConfig {
                            src: p.src.clone(),
                            dst: p.dst.clone(),
                            mode: mode.clone(),
                            via: p.via.clone(),
                            fallback: p.fallback,
                            max_loss_pct: p.max_loss_pct,
                            relay_failover: None,
                        });
                    }
                    if ipv4_matches_pattern(ip, &p.dst) || is_path_relay {
                        let mut rev_via = p.via.clone();
                        rev_via.reverse();
                        device_policies.push(RoutePolicyConfig {
                            src: p.dst.clone(),
                            dst: p.src.clone(),
                            mode: mode.clone(),
                            via: rev_via,
                            fallback: p.fallback,
                            max_loss_pct: p.max_loss_pct,
                            relay_failover: None,
                        });
                    }

                    if p.protect_relay && p.via.iter().any(|v| ipv4_matches_pattern(ip, v)) {
                        if !relay_whitelist.contains(&p.src) {
                            relay_whitelist.push(p.src.clone());
                        }
                        if !relay_whitelist.contains(&p.dst) {
                            relay_whitelist.push(p.dst.clone());
                        }
                    }
                }
            }

            cfg.route_policies_json = if device_policies.is_empty() {
                None
            } else {
                serde_json::to_string(&device_policies).ok()
            };
            cfg.relay_peer_whitelist = relay_whitelist;

            // Editing one policy must not restart every network owned by the
            // user. Unchanged instances already have the desired configuration.
            if cfg == original_cfg {
                continue;
            }

            let new_cfg_str = serde_json::to_string(&cfg).map_err(Self::err_internal)?;
            sqlx::query(
                    "UPDATE user_running_network_configs SET network_config = ? WHERE user_id = ? AND device_id = ? AND network_instance_id = ?"
                )
                .bind(new_cfg_str)
                .bind(user_id)
                .bind(&dev_id_str)
                .bind(&inst_id_str)
                .execute(&pool)
                .await
                .map_err(Self::err_internal)?;

            // Persist policies for stopped instances without starting them.
            if !disabled {
                if let Err(error) = client_mgr
                    .handle_run_network_instance((user_id, dev_uuid), cfg, false)
                    .await
                {
                    tracing::warn!(?error, %dev_uuid, %inst_id_str, "policy saved but live application failed");
                }
            }
        }
        Ok(())
    }

    async fn handle_list_policies(
        auth_session: AuthSession,
        State(client_mgr): AppState,
    ) -> Result<Json<Vec<RoutePolicyDto>>, HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();
        Ok(Json(Self::load_policies_for_user(&pool, user_id).await?))
    }

    async fn handle_create_policy(
        auth_session: AuthSession,
        State(client_mgr): AppState,
        Json(payload): Json<RoutePolicyDto>,
    ) -> Result<Json<RoutePolicyDto>, HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();
        if payload.mode == "relay_failover" {
            Self::validate_failover(
                &pool,
                user_id,
                None,
                &payload.src,
                &payload.dst,
                &payload.via,
            )
            .await?;
        }
        let via_json = serde_json::to_string(&payload.via).unwrap_or_else(|_| "[]".into());
        let now = chrono::Utc::now().to_rfc3339();
        let res = sqlx::query(
            r#"
            INSERT INTO route_policies (user_id, priority, src, dst, mode, via, fallback, max_loss_pct, enabled, protect_relay, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(user_id)
        .bind(payload.priority)
        .bind(&payload.src)
        .bind(&payload.dst)
        .bind(&payload.mode)
        .bind(via_json)
        .bind(if payload.fallback { 1 } else { 0 })
        .bind(payload.max_loss_pct)
        .bind(if payload.enabled { 1 } else { 0 })
        .bind(if payload.protect_relay { 1 } else { 0 })
        .bind(now)
        .execute(&pool)
        .await
        .map_err(Self::err_internal)?;

        Self::sync_policies_to_devices(&client_mgr, user_id).await?;
        let mut created = payload;
        created.id = res.last_insert_rowid();
        Ok(Json(created))
    }

    async fn handle_update_policy(
        auth_session: AuthSession,
        State(client_mgr): AppState,
        Path(id): Path<i64>,
        Json(payload): Json<UpdateRoutePolicyReq>,
    ) -> Result<(), HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();

        let row = sqlx::query(
            "SELECT priority, src, dst, mode, via, fallback, max_loss_pct, enabled, protect_relay FROM route_policies WHERE id = ? AND user_id = ?"
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&pool)
        .await
        .map_err(Self::err_internal)?;

        let Some(r) = row else {
            return Err((
                StatusCode::NOT_FOUND,
                other_error("Policy not found").into(),
            ));
        };

        let curr_priority: i32 = r.get(0);
        let curr_src: String = r.get(1);
        let curr_dst: String = r.get(2);
        let curr_mode: String = r.get(3);
        let curr_via_str: String = r.get(4);
        let curr_fallback: i32 = r.get(5);
        let curr_max_loss: f64 = r.get(6);
        let curr_enabled: i32 = r.get(7);
        let curr_protect: i32 = r.get(8);

        let new_priority = payload.priority.unwrap_or(curr_priority);
        let new_src = payload.src.unwrap_or(curr_src);
        let new_dst = payload.dst.unwrap_or(curr_dst);
        let new_mode = payload.mode.unwrap_or(curr_mode);
        let new_via_str = if let Some(via) = payload.via {
            serde_json::to_string(&via).unwrap_or_else(|_| "[]".into())
        } else {
            curr_via_str
        };
        let new_fallback = payload
            .fallback
            .map(|b| if b { 1 } else { 0 })
            .unwrap_or(curr_fallback);
        let new_max_loss = payload.max_loss_pct.unwrap_or(curr_max_loss);
        let new_enabled = payload
            .enabled
            .map(|b| if b { 1 } else { 0 })
            .unwrap_or(curr_enabled);
        let new_protect = payload
            .protect_relay
            .map(|b| if b { 1 } else { 0 })
            .unwrap_or(curr_protect);
        if new_mode == "relay_failover" && new_enabled != 0 {
            let via = serde_json::from_str::<Vec<String>>(&new_via_str).unwrap_or_default();
            Self::validate_failover(&pool, user_id, Some(id), &new_src, &new_dst, &via).await?;
        }

        sqlx::query(
            r#"
            UPDATE route_policies
            SET priority = ?, src = ?, dst = ?, mode = ?, via = ?, fallback = ?, max_loss_pct = ?, enabled = ?, protect_relay = ?
            WHERE id = ? AND user_id = ?
            "#,
        )
        .bind(new_priority)
        .bind(new_src)
        .bind(new_dst)
        .bind(new_mode)
        .bind(new_via_str)
        .bind(new_fallback)
        .bind(new_max_loss)
        .bind(new_enabled)
        .bind(new_protect)
        .bind(id)
        .bind(user_id)
        .execute(&pool)
        .await
        .map_err(Self::err_internal)?;

        Self::sync_policies_to_devices(&client_mgr, user_id).await?;
        Ok(())
    }

    async fn handle_delete_policy(
        auth_session: AuthSession,
        State(client_mgr): AppState,
        Path(id): Path<i64>,
    ) -> Result<(), HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();
        sqlx::query("DELETE FROM route_policies WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(user_id)
            .execute(&pool)
            .await
            .map_err(Self::err_internal)?;
        Self::sync_policies_to_devices(&client_mgr, user_id).await?;
        Ok(())
    }

    async fn handle_get_template(
        auth_session: AuthSession,
        State(client_mgr): AppState,
    ) -> Result<Json<Option<NetworkTemplateDto>>, HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();
        let row = sqlx::query("SELECT template_json FROM network_templates WHERE user_id = ?")
            .bind(user_id)
            .fetch_optional(&pool)
            .await
            .map_err(Self::err_internal)?;
        if let Some(r) = row {
            let s: String = r.get(0);
            let tpl: Option<NetworkTemplateDto> = serde_json::from_str(&s).ok();
            Ok(Json(tpl))
        } else {
            Ok(Json(None))
        }
    }

    async fn handle_save_template(
        auth_session: AuthSession,
        State(client_mgr): AppState,
        Json(payload): Json<NetworkTemplateDto>,
    ) -> Result<(), HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();
        let s = serde_json::to_string(&payload).map_err(Self::err_internal)?;
        sqlx::query(
            r#"
            INSERT INTO network_templates (user_id, template_json)
            VALUES (?, ?)
            ON CONFLICT(user_id) DO UPDATE SET template_json = excluded.template_json
            "#,
        )
        .bind(user_id)
        .bind(s)
        .execute(&pool)
        .await
        .map_err(Self::err_internal)?;
        Ok(())
    }

    async fn handle_join_template(
        auth_session: AuthSession,
        State(client_mgr): AppState,
        Path(machine_id): Path<uuid::Uuid>,
        Json(payload): Json<JoinTemplateReq>,
    ) -> Result<(), HttpHandleError> {
        let user_id = Self::get_user_id(&auth_session)?;
        let pool = client_mgr.db().inner();
        let row = sqlx::query("SELECT template_json FROM network_templates WHERE user_id = ?")
            .bind(user_id)
            .fetch_optional(&pool)
            .await
            .map_err(Self::err_internal)?;
        let Some(r) = row else {
            return Err((
                StatusCode::BAD_REQUEST,
                other_error("请先保存全局网络模板").into(),
            ));
        };
        let tpl: NetworkTemplateDto =
            serde_json::from_str(&r.get::<String, _>(0)).map_err(Self::err_internal)?;

        let inst_id = uuid::Uuid::new_v4();
        let mut cfg = NetworkConfig::default();
        cfg.instance_id = Some(inst_id.to_string());
        cfg.dhcp = Some(false);
        cfg.virtual_ipv4 = Some(payload.virtual_ipv4);
        cfg.network_length = Some(tpl.network_length);
        cfg.network_name = Some(tpl.network_name);
        cfg.network_secret = Some(tpl.network_secret);
        cfg.networking_method = Some(1);
        cfg.peer_urls = tpl.peer_urls;
        cfg.listener_urls = tpl.listener_urls;
        cfg.latency_first = Some(tpl.latency_first);
        cfg.multi_thread = Some(tpl.multi_thread);
        cfg.bind_device = Some(tpl.bind_device);
        cfg.enable_kcp_proxy = Some(tpl.enable_kcp_proxy);
        cfg.disable_relay_data = Some(payload.disable_relay_data.unwrap_or(tpl.disable_relay_data));

        client_mgr
            .handle_run_network_instance((user_id, machine_id), cfg, true)
            .await
            .map_err(|e| Self::err_internal(format!("{:?}", e)))?;

        if payload.alias.is_some() || payload.tags.is_some() {
            let alias = payload.alias.unwrap_or_default();
            let tags = serde_json::to_string(&payload.tags.unwrap_or_default())
                .unwrap_or_else(|_| "[]".into());
            let _ = sqlx::query(
                r#"
                INSERT INTO device_metadata (user_id, device_id, alias, tags)
                VALUES (?, ?, ?, ?)
                ON CONFLICT(user_id, device_id) DO UPDATE SET alias = excluded.alias, tags = excluded.tags
                "#,
            )
            .bind(user_id)
            .bind(machine_id.to_string())
            .bind(alias)
            .bind(tags)
            .execute(&pool)
            .await;
        }

        Self::sync_policies_to_devices(&client_mgr, user_id).await?;
        Ok(())
    }

    pub fn build_route() -> Router<AppStateInner> {
        Router::new()
            .route("/api/v1/pro/overview", get(Self::handle_overview))
            .route(
                "/api/v1/pro/metadata/:machine-id",
                put(Self::handle_update_metadata),
            )
            .route(
                "/api/v1/pro/policies",
                get(Self::handle_list_policies).post(Self::handle_create_policy),
            )
            .route(
                "/api/v1/pro/policies/:id",
                put(Self::handle_update_policy).delete(Self::handle_delete_policy),
            )
            .route(
                "/api/v1/pro/template",
                get(Self::handle_get_template).put(Self::handle_save_template),
            )
            .route(
                "/api/v1/pro/template/join/:machine-id",
                post(Self::handle_join_template),
            )
    }
}
