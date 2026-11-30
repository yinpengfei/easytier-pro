use std::{collections::HashSet, sync::Arc};

use crate::{
    common::config::{
        ConfigFileControl, ConfigFilePermission, ConfigLoader, ConfigSource, TomlConfigLoader,
    },
    instance_manager::NetworkInstanceManager,
    proto::{
        api::{
            config::GetConfigRequest,
            manage::{
                CollectNetworkInfoRequest, CollectNetworkInfoResponse,
                DeleteNetworkInstanceRequest, DeleteNetworkInstanceResponse,
                GetNetworkInstanceConfigRequest, GetNetworkInstanceConfigResponse,
                ListNetworkInstanceMetaRequest, ListNetworkInstanceMetaResponse,
                ListNetworkInstanceRequest, ListNetworkInstanceResponse,
                NetworkInstanceRunningInfoMap, NetworkMeta, RetainNetworkInstanceRequest,
                RetainNetworkInstanceResponse, RunNetworkInstanceRequest,
                RunNetworkInstanceResponse, ValidateConfigRequest, ValidateConfigResponse,
                WebClientService,
            },
        },
        rpc_types::{self, controller::BaseController},
    },
    web_client::WebClientHooks,
};

#[derive(Clone)]
pub struct InstanceManageRpcService {
    manager: Arc<NetworkInstanceManager>,
    hooks: Arc<dyn WebClientHooks>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pro_run_rpc_reports_listener_start_failure() {
        let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = occupied.local_addr().unwrap().port();
        let manager = Arc::new(NetworkInstanceManager::new());
        let service =
            InstanceManageRpcService::new(manager, Arc::new(crate::web_client::DefaultHooks));
        let cfg = test_config(port);
        let result = service
            .run_network_instance(
                BaseController::default(),
                RunNetworkInstanceRequest {
                    config: Some(cfg),
                    overwrite: true,
                    ..Default::default()
                },
            )
            .await;
        let error = result.expect_err("RPC must not report success for a failed instance");
        assert!(
            format!("{error:?}").contains("failed to listen"),
            "unexpected startup failure: {error:?}"
        );
    }
    fn test_config(port: u16) -> crate::proto::api::manage::NetworkConfig {
        let loader = TomlConfigLoader::default();
        loader.set_listeners(vec![format!("tcp://127.0.0.1:{port}").parse().unwrap()]);
        let mut flags = loader.get_flags();
        flags.no_tun = true;
        flags.enable_ipv6 = false;
        loader.set_flags(flags);
        crate::proto::api::manage::NetworkConfig::new_from_config(loader).unwrap()
    }

    #[tokio::test]
    async fn pro_policy_update_keeps_instance_and_listener_alive() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let manager = Arc::new(NetworkInstanceManager::new());
        let service = InstanceManageRpcService::new(
            manager.clone(),
            Arc::new(crate::web_client::DefaultHooks),
        );
        let mut cfg = test_config(port);
        let id = cfg.instance_id.as_ref().unwrap().parse().unwrap();
        let request = |cfg| RunNetworkInstanceRequest {
            config: Some(cfg),
            overwrite: true,
            source: ConfigSource::User.to_rpc(),
            ..Default::default()
        };
        service
            .run_network_instance(BaseController::default(), request(cfg.clone()))
            .await
            .unwrap();
        let original_api = manager.get_instance_service(&id).unwrap();
        cfg.route_policies_json =
            Some(r#"[{"src":"10.42.0.1","dst":"10.42.0.2","mode":"best_quality"}]"#.into());
        cfg.relay_peer_whitelist = vec!["10.42.0.1".into()];
        service
            .run_network_instance(BaseController::default(), request(cfg.clone()))
            .await
            .unwrap();
        assert!(
            Arc::ptr_eq(&original_api, &manager.get_instance_service(&id).unwrap()),
            "policy-only updates must not restart the instance"
        );
        let ctx = original_api.get_global_ctx().unwrap();
        assert_eq!(ctx.get_route_policies().len(), 1);
        assert_eq!(ctx.get_relay_peer_whitelist().as_ref(), &["10.42.0.1"]);
        cfg.route_policies_json = None;
        cfg.relay_peer_whitelist.clear();
        service
            .run_network_instance(BaseController::default(), request(cfg.clone()))
            .await
            .unwrap();
        assert!(ctx.get_route_policies().is_empty());
        assert!(ctx.get_relay_peer_whitelist().is_empty());
        assert!(Arc::ptr_eq(
            &original_api,
            &manager.get_instance_service(&id).unwrap()
        ));
        let new_port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        cfg.listener_urls = vec![format!("tcp://127.0.0.1:{new_port}")];
        service
            .run_network_instance(BaseController::default(), request(cfg))
            .await
            .unwrap();
        assert!(
            !Arc::ptr_eq(&original_api, &manager.get_instance_service(&id).unwrap()),
            "listener changes still require replacement"
        );
        let _released = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .expect("old listener port must be released even with an old API handle");
    }
}

impl InstanceManageRpcService {
    pub fn new(manager: Arc<NetworkInstanceManager>, hooks: Arc<dyn WebClientHooks>) -> Self {
        Self { manager, hooks }
    }
}

#[async_trait::async_trait]
impl WebClientService for InstanceManageRpcService {
    type Controller = BaseController;

    async fn validate_config(
        &self,
        _: BaseController,
        req: ValidateConfigRequest,
    ) -> Result<ValidateConfigResponse, rpc_types::error::Error> {
        let toml_config = req.config.unwrap_or_default().gen_config()?.dump();
        Ok(ValidateConfigResponse { toml_config })
    }

    async fn run_network_instance(
        &self,
        _: BaseController,
        req: RunNetworkInstanceRequest,
    ) -> Result<RunNetworkInstanceResponse, rpc_types::error::Error> {
        let _mutation_guard = self.manager.lock_mutations().await;
        if req.config.is_none() {
            return Err(anyhow::anyhow!("config is required").into());
        }
        let cfg = req.config.unwrap().gen_config()?;
        let mut effective_id = cfg.get_id();
        if let Some(inst_id) = req.inst_id {
            effective_id = inst_id.into();
            cfg.set_id(effective_id);
        }
        let requested_source = ConfigSource::from_rpc(req.source);
        let resp = RunNetworkInstanceResponse {
            inst_id: Some(effective_id.into()),
        };

        let mut control = if let Some(control) =
            self.manager.get_instance_config_control(&effective_id)
        {
            let existing_source = self
                .manager
                .get_instance_network_config_source(&effective_id);
            let error_msg = self
                .manager
                .get_network_info(&effective_id)
                .await
                .and_then(|i| i.error_msg)
                .unwrap_or_default();

            if !req.overwrite && error_msg.is_empty() {
                return Ok(resp);
            }
            if control.is_read_only() {
                return Err(anyhow::anyhow!(
                    "instance {} is read-only, cannot be overwritten",
                    effective_id
                )
                .into());
            }

            if let Some(path) = control.path.as_ref() {
                let real_control = ConfigFileControl::from_path(path.clone()).await;
                if real_control.is_read_only() {
                    return Err(anyhow::anyhow!(
                        "config file {} is read-only, cannot be overwritten",
                        path.display()
                    )
                    .into());
                }
            }

            cfg.set_network_config_source(requested_source.or(existing_source));

            if let Some(api) = self.manager.get_instance_service(&effective_id)
                && let Some(ctx) = api.get_global_ctx()
            {
                let before = TomlConfigLoader::new_from_str(&ctx.config.dump())?;
                let after = TomlConfigLoader::new_from_str(&cfg.dump())?;
                for comparison in [&before, &after] {
                    comparison.set_route_policies(vec![]);
                    comparison.set_relay_peer_whitelist(vec![]);
                    comparison.set_network_config_source(Some(cfg.get_network_config_source()));
                }
                if before.dump() == after.dump() {
                    self.hooks
                        .pre_run_network_instance(&cfg)
                        .await
                        .map_err(|e| anyhow::anyhow!("pre-run hook failed: {}", e))?;
                    if let Some(path) = control.path.as_ref() {
                        std::fs::write(path, cfg.dump()).map_err(anyhow::Error::from)?;
                    }
                    ctx.set_route_policies(cfg.get_route_policies());
                    ctx.set_relay_peer_whitelist(cfg.get_relay_peer_whitelist());
                    ctx.config
                        .set_network_config_source(Some(cfg.get_network_config_source()));
                    if let Err(error) = self.hooks.post_run_network_instance(&effective_id).await {
                        tracing::warn!(%error, "post-run hook failed after live policy update");
                    }
                    return Ok(resp);
                }
            }

            self.manager.delete_network_instance(vec![effective_id])?;
            control.clone()
        } else if let Some(config_dir) = self.manager.get_config_dir() {
            cfg.set_network_config_source(requested_source);
            ConfigFileControl::new(
                Some(config_dir.join(format!("{}.toml", effective_id))),
                ConfigFilePermission::default(),
            )
        } else {
            cfg.set_network_config_source(requested_source);
            ConfigFileControl::new(None, ConfigFilePermission::default())
        };

        if !control.is_read_only()
            && let Some(config_file) = control.path.as_ref()
            && let Err(e) = std::fs::write(config_file, cfg.dump())
        {
            tracing::warn!(
                "failed to write config file {}: {}",
                config_file.display(),
                e
            );
            control.set_read_only(true);
        }

        if let Err(e) = self.hooks.pre_run_network_instance(&cfg).await {
            return Err(anyhow::anyhow!("pre-run hook failed: {}", e).into());
        }

        self.manager.run_network_instance(cfg, true, control)?;
        self.manager.wait_instance_ready(&effective_id).await?;
        println!("instance {} started", effective_id);

        if let Err(e) = self.hooks.post_run_network_instance(&effective_id).await {
            tracing::warn!("post-run hook failed: {}", e);
        }

        Ok(resp)
    }

    async fn retain_network_instance(
        &self,
        _: BaseController,
        req: RetainNetworkInstanceRequest,
    ) -> Result<RetainNetworkInstanceResponse, rpc_types::error::Error> {
        let _mutation_guard = self.manager.lock_mutations().await;
        let remain = self
            .manager
            .retain_network_instance(req.inst_ids.into_iter().map(Into::into).collect())?;
        println!("instance {:?} retained", remain);
        Ok(RetainNetworkInstanceResponse {
            remain_inst_ids: remain.iter().map(|item| (*item).into()).collect(),
        })
    }

    async fn collect_network_info(
        &self,
        _: BaseController,
        req: CollectNetworkInfoRequest,
    ) -> Result<CollectNetworkInfoResponse, rpc_types::error::Error> {
        let mut ret = NetworkInstanceRunningInfoMap {
            map: self
                .manager
                .collect_network_infos()
                .await?
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        };
        let include_inst_ids = req
            .inst_ids
            .iter()
            .cloned()
            .map(|id| id.to_string())
            .collect::<Vec<_>>();
        if !include_inst_ids.is_empty() {
            let mut to_remove = Vec::new();
            for (k, _) in ret.map.iter() {
                if !include_inst_ids.contains(k) {
                    to_remove.push(k.clone());
                }
            }

            for k in to_remove {
                ret.map.remove(&k);
            }
        }
        Ok(CollectNetworkInfoResponse { info: Some(ret) })
    }

    //   rpc ListNetworkInstance(ListNetworkInstanceRequest) returns (ListNetworkInstanceResponse) {}
    async fn list_network_instance(
        &self,
        _: BaseController,
        _: ListNetworkInstanceRequest,
    ) -> Result<ListNetworkInstanceResponse, rpc_types::error::Error> {
        Ok(ListNetworkInstanceResponse {
            inst_ids: self
                .manager
                .list_network_instance_ids()
                .into_iter()
                .map(Into::into)
                .collect(),
        })
    }

    //   rpc DeleteNetworkInstance(DeleteNetworkInstanceRequest) returns (DeleteNetworkInstanceResponse) {}
    async fn delete_network_instance(
        &self,
        _: BaseController,
        req: DeleteNetworkInstanceRequest,
    ) -> Result<DeleteNetworkInstanceResponse, rpc_types::error::Error> {
        let _mutation_guard = self.manager.lock_mutations().await;
        let inst_ids: HashSet<uuid::Uuid> = req.inst_ids.into_iter().map(Into::into).collect();

        let hook_ids: Vec<uuid::Uuid> = inst_ids.iter().cloned().collect();

        let inst_ids = self
            .manager
            .iter()
            .filter(|v| inst_ids.contains(v.key()))
            .filter(|v| v.get_config_file_control().is_deletable())
            .map(|v| *v.key())
            .collect::<Vec<_>>();
        let config_files = inst_ids
            .iter()
            .filter_map(|id| {
                self.manager
                    .get_instance_config_control(id)
                    .and_then(|control| control.path)
            })
            .collect::<Vec<_>>();
        let remain_inst_ids = self.manager.delete_network_instance(inst_ids)?;
        println!("instance {:?} retained", remain_inst_ids);

        if let Err(e) = self.hooks.post_remove_network_instances(&hook_ids).await {
            tracing::warn!("post-remove hook failed: {}", e);
        }

        for config_file in config_files {
            if let Err(e) = std::fs::remove_file(&config_file) {
                tracing::warn!(
                    "failed to remove config file {}: {}",
                    config_file.display(),
                    e
                );
            }
        }
        Ok(DeleteNetworkInstanceResponse {
            remain_inst_ids: remain_inst_ids.into_iter().map(Into::into).collect(),
        })
    }

    async fn get_network_instance_config(
        &self,
        _: BaseController,
        req: GetNetworkInstanceConfigRequest,
    ) -> Result<GetNetworkInstanceConfigResponse, rpc_types::error::Error> {
        let inst_id: uuid::Uuid = req
            .inst_id
            .ok_or_else(|| anyhow::anyhow!("instance id is required"))?
            .into();

        let control = self
            .manager
            .get_instance_config_control(&inst_id)
            .ok_or_else(|| anyhow::anyhow!("instance config control not found"))?;

        if control.is_read_only() {
            return Err(anyhow::anyhow!(
                "Configuration for instance {} is read-only (uses environment variables) and cannot be retrieved via API. \
                 Please access the configuration file directly on the file system.",
                inst_id
            )
            .into());
        }

        let config = self
            .manager
            .get_instance_service(&inst_id)
            .ok_or_else(|| anyhow::anyhow!("instance service not found"))?
            .get_config_service()
            .get_config(BaseController::default(), GetConfigRequest::default())
            .await?
            .config;
        Ok(GetNetworkInstanceConfigResponse {
            config,
            source: self
                .manager
                .get_instance_network_config_source(&inst_id)
                .unwrap_or(ConfigSource::User)
                .to_rpc(),
        })
    }

    async fn list_network_instance_meta(
        &self,
        _: BaseController,
        req: ListNetworkInstanceMetaRequest,
    ) -> Result<ListNetworkInstanceMetaResponse, rpc_types::error::Error> {
        let mut metas = Vec::with_capacity(req.inst_ids.len());
        for inst_id in req.inst_ids {
            let inst_id: uuid::Uuid = (inst_id).into();
            let Some(control) = self.manager.get_instance_config_control(&inst_id) else {
                continue;
            };
            let Some(network_name) = self.manager.get_network_name(&inst_id) else {
                continue;
            };
            let Some(instance_name) = self.manager.get_instance_name(&inst_id) else {
                continue;
            };
            let meta = NetworkMeta {
                inst_id: Some(inst_id.into()),
                network_name,
                config_permission: control.permission.into(),
                instance_name,
                source: self
                    .manager
                    .get_instance_network_config_source(&inst_id)
                    .unwrap_or(ConfigSource::User)
                    .to_rpc(),
            };
            metas.push(meta);
        }
        Ok(ListNetworkInstanceMetaResponse { metas })
    }
}
