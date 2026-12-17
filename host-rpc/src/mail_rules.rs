//! Local mail-rule commands. Not exposed to MCP.
use lettai_core::{AppError, SaveMailRuleRequest};
use serde::Deserialize;
use serde_json::Value;

use crate::{HostRpcContext, IdArgs, parse_args, to_json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnabledArgs {
    id: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReorderArgs {
    ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}

pub async fn dispatch<C: HostRpcContext>(
    ctx: &C,
    command: &str,
    payload: Value,
) -> Option<Result<Value, AppError>> {
    match command {
        "mail_rules_list" => Some(
            async {
                let _args: EmptyArgs = parse_args(payload)?;
                to_json(ctx.run_core(|core| core.list_mail_rules()).await?)
            }
            .await,
        ),
        "mail_rules_save" => Some(
            async {
                let request: SaveMailRuleRequest = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.save_mail_rule(&request))
                        .await?,
                )
            }
            .await,
        ),
        "mail_rules_delete" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                ctx.run_core(move |core| core.delete_mail_rule(&args.id))
                    .await?;
                Ok(Value::Null)
            }
            .await,
        ),
        "mail_rules_set_enabled" => Some(
            async {
                let args: EnabledArgs = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.set_mail_rule_enabled(&args.id, args.enabled))
                        .await?,
                )
            }
            .await,
        ),
        "mail_rules_reorder" => Some(
            async {
                let args: ReorderArgs = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.reorder_mail_rules(&args.ids))
                        .await?,
                )
            }
            .await,
        ),
        "mail_rules_apply" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.apply_mail_rule(&args.id))
                        .await?,
                )
            }
            .await,
        ),
        _ => None,
    }
}
