//! Local schedules and calendar subscriptions.

use lettai_core::{AppError, schedules};
use serde_json::Value;

use crate::{HostRpcContext, IdArgs, WriteArgs, parse_args, to_json};

pub(crate) async fn dispatch<C: HostRpcContext>(
    ctx: &C,
    command: &str,
    payload: Value,
) -> Option<Result<Value, AppError>> {
    match command {
        "schedules_window" => Some(
            async {
                let args: WriteArgs<schedules::ScheduleRange> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.schedule_window(args.request))
                        .await?,
                )
            }
            .await,
        ),
        "schedules_save_event" => Some(
            async {
                let args: WriteArgs<schedules::SaveScheduleEvent> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.save_schedule_event(args.request))
                        .await?,
                )
            }
            .await,
        ),
        "schedules_delete_event" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.delete_schedule_event(&args.id))
                        .await?,
                )
            }
            .await,
        ),
        "schedules_subscribe" => Some(
            async {
                let args: WriteArgs<schedules::SubscribeSchedule> = parse_args(payload)?;
                let url = args.request.url;
                let name = args.request.name;
                let color = args.request.color;
                let ics = schedules::download_ics(&url).await?;
                to_json(
                    ctx.run_core(move |core| core.subscribe_calendar(&url, name, &color, &ics))
                        .await?,
                )
            }
            .await,
        ),
        "schedules_refresh" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                let id = args.id;
                let url = ctx
                    .run_core({
                        let id = id.clone();
                        move |core| core.calendar_subscription_url(&id)
                    })
                    .await?;
                let ics = match schedules::download_ics(&url).await {
                    Ok(ics) => ics,
                    Err(error) => {
                        let _ = ctx
                            .run_core({
                                let id = id.clone();
                                move |core| core.note_calendar_error(&id)
                            })
                            .await;
                        return Err(error);
                    }
                };
                to_json(
                    ctx.run_core(move |core| core.refresh_calendar(&id, &ics))
                        .await?,
                )
            }
            .await,
        ),
        "schedules_delete_source" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.delete_calendar_source(&args.id))
                        .await?,
                )
            }
            .await,
        ),
        "schedules_set_visible" => Some(
            async {
                let args: WriteArgs<schedules::ScheduleVisibility> = parse_args(payload)?;
                let id = args.request.id;
                let visible = args.request.visible;
                to_json(
                    ctx.run_core(move |core| core.set_calendar_visible(&id, visible))
                        .await?,
                )
            }
            .await,
        ),
        "schedules_set_sync" => Some(
            async {
                let args: WriteArgs<schedules::ScheduleSync> = parse_args(payload)?;
                let minutes = args.request.minutes;
                to_json(
                    ctx.run_core(move |core| core.set_calendar_sync_minutes(minutes))
                        .await?,
                )
            }
            .await,
        ),
        _ => None,
    }
}
