//! Built-in assistant commands. Main window only: the composer windows and
//! mail content never reach them (`window_access`, capabilities). The run
//! itself lives in `lettai_core::Assistant`; this module delegates through
//! `lettai_host_rpc`.

use crate::rpc_bridge::desktop_rpc_commands;

desktop_rpc_commands!(
    assistant_start,
    assistant_cancel,
    assistant_snapshot,
    assistant_respond,
    assistant_grant_consent,
    assistant_revoke_consent,
    assistant_list_conversations,
    assistant_get_conversation,
    assistant_delete_conversation,
    assistant_clear_conversations,
    assistant_email_summary,
    assistant_header_analysis,
    assistant_clear_email_summaries,
    assistant_list_period_digests,
);
