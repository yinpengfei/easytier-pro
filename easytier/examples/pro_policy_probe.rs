//! Root/local RPC regression probe. Adds an inert rule, then restores the
//! original policy through the same management RPC used by the controller.
use anyhow::{Context, ensure};
use easytier::{
    proto::{
        api::manage::{
            CollectNetworkInfoRequest, GetNetworkInstanceConfigRequest, RunNetworkInstanceRequest,
            WebClientService, WebClientServiceClientFactory,
        },
        rpc_impl::standalone::StandAloneClient,
        rpc_types::controller::BaseController,
    },
    tunnel::tcp::TcpTunnelConnector,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let id: uuid::Uuid = std::env::args()
        .nth(1)
        .context("provide the existing instance UUID")?
        .parse()?;
    let mut transport =
        StandAloneClient::new(TcpTunnelConnector::new("tcp://127.0.0.1:15888".parse()?));
    let client = transport
        .scoped_client::<WebClientServiceClientFactory<BaseController>>(String::new())
        .await?;
    let response = client
        .get_network_instance_config(
            BaseController::default(),
            GetNetworkInstanceConfigRequest {
                inst_id: Some(id.into()),
            },
        )
        .await?;
    let original = response.config.context("instance config missing")?;
    let before = client
        .collect_network_info(
            BaseController::default(),
            CollectNetworkInfoRequest {
                inst_ids: vec![id.into()],
            },
        )
        .await?;
    let before_peer = before
        .info
        .context("network info missing")?
        .map
        .remove(&id.to_string())
        .context("instance info missing")?
        .my_node_info
        .context("node info missing")?
        .peer_id;
    let mut changed = original.clone();
    let mut policies: Vec<serde_json::Value> =
        serde_json::from_str(changed.route_policies_json.as_deref().unwrap_or("[]"))?;
    policies
        .push(serde_json::json!({"src":"198.18.255.254","dst":"198.18.255.253","mode":"default"}));
    changed.route_policies_json = Some(serde_json::to_string(&policies)?);
    let apply = client
        .run_network_instance(
            BaseController::default(),
            RunNetworkInstanceRequest {
                inst_id: Some(id.into()),
                config: Some(changed),
                overwrite: true,
                source: response.source,
            },
        )
        .await;
    let during = client
        .collect_network_info(
            BaseController::default(),
            CollectNetworkInfoRequest {
                inst_ids: vec![id.into()],
            },
        )
        .await;
    // Always attempt restoration, including when application or inspection fails.
    client
        .run_network_instance(
            BaseController::default(),
            RunNetworkInstanceRequest {
                inst_id: Some(id.into()),
                config: Some(original.clone()),
                overwrite: true,
                source: response.source,
            },
        )
        .await
        .context("restoring original configuration failed")?;
    apply.context("inert policy update failed")?;
    let after_peer = during?
        .info
        .context("network info missing after update")?
        .map
        .remove(&id.to_string())
        .context("instance missing after update")?
        .my_node_info
        .context("node info missing after update")?
        .peer_id;
    let restored = client
        .get_network_instance_config(
            BaseController::default(),
            GetNetworkInstanceConfigRequest {
                inst_id: Some(id.into()),
            },
        )
        .await?
        .config
        .context("restored configuration missing")?;
    ensure!(
        restored.route_policies_json == original.route_policies_json
            && restored.relay_peer_whitelist == original.relay_peer_whitelist,
        "policy restoration differs from original"
    );
    ensure!(
        before_peer == after_peer,
        "policy update restarted the instance"
    );
    println!("policy_update=ok peer_id_unchanged=true original_policies_restored=true");
    Ok(())
}
