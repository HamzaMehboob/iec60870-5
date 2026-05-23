//! Default IEC 60870-5-104 command replies (used by [`super::handler::DefaultCommandHandler`]).
//!
//! Implement [`super::handler::MasterCommandHandler`] in your app; call these helpers from
//! your overrides when you want standard ACT_CON / interrogation behaviour.

use std::io;

use chrono::Local;

use crate::asdu_transport::AsduSender;

use crate::asdu::{self, C_DC_NA_1, C_RC_NA_1, C_SC_NA_1};
use crate::cs104::asdu::{
    encode_c_ci_na_1, encode_c_cs_na_1, encode_c_ic_na_1, encode_command_act_con, encode_cp56time2a,
    encode_m_it_na_1, COT_ACTIVATION_CON, COT_ACTIVATION_TERM, COT_COUNTER_INTERROGATED,
    COT_INTERROGATED,
};
use crate::cs104::connection::Cs104Connection;
use crate::cs104::handler::{CommandContext, MasterCommand};
use crate::cs104::interactive::send_all_points;
use std::net::TcpStream;

/// Legacy entry point — prefer [`crate::cs104::handler::dispatch_master_command`].
pub fn respond_to_master_command(
    conn: &mut Cs104Connection<TcpStream>,
    license: &crate::LicenseManager,
    state: &crate::cs104::interactive::OutstationState,
    map: crate::cs104::interactive::DemoPointMap,
    cmd: &crate::cs104::asdu::ReceivedAsdu,
) -> io::Result<()> {
    use crate::cs104::handler::{DefaultCommandHandler, dispatch_master_command};
    let mut ctx = CommandContext::new(conn, license, state, &map, cmd);
    dispatch_master_command(&DefaultCommandHandler, &mut ctx)
}

/// Send activation confirm immediately (before interrogated data or ACT_TERM).
pub fn send_instant_activation_confirm<S: AsduSender + ?Sized>(
    ctx: &mut CommandContext<'_, S>,
    kind: &MasterCommand,
) -> io::Result<()> {
    let cmd = ctx.cmd;
    let reply_ca = ctx.reply_ca;
    match kind {
        MasterCommand::GeneralInterrogation { qoi } => {
            ctx.conn.send_asdu(&encode_c_ic_na_1(
                reply_ca,
                cmd.ioa,
                COT_ACTIVATION_CON,
                *qoi,
            ))?;
            println!("  -> C_IC_NA_1 ACT_CON (instant) CA={reply_ca} QOI={qoi}");
        }
        MasterCommand::CounterInterrogation { qoi } => {
            ctx.conn.send_asdu(&encode_c_ci_na_1(
                reply_ca,
                cmd.ioa,
                COT_ACTIVATION_CON,
                *qoi,
            ))?;
            println!("  -> C_CI_NA_1 ACT_CON (instant) CA={reply_ca} QOI={qoi}");
        }
        MasterCommand::ClockSync { time } => {
            let time = clock_sync_time(cmd, *time);
            ctx.conn.send_asdu(&encode_c_cs_na_1(
                reply_ca,
                cmd.ioa,
                COT_ACTIVATION_CON,
                &time,
            ))?;
            println!(
                "  -> C_CS_NA_1 ACT_CON (instant) CA={reply_ca} IOA={}",
                cmd.ioa
            );
        }
        MasterCommand::SingleCommand { payload, .. } => {
            instant_control_act_con(ctx, C_SC_NA_1, payload)?;
        }
        MasterCommand::DoubleCommand { payload, .. } => {
            instant_control_act_con(ctx, C_DC_NA_1, payload)?;
        }
        MasterCommand::RegulatingStepCommand { payload } => {
            instant_control_act_con(ctx, C_RC_NA_1, payload)?;
        }
        MasterCommand::SetpointCommand { type_id, payload } => {
            instant_control_act_con(ctx, *type_id, payload)?;
        }
        MasterCommand::Unknown { type_id } => {
            instant_control_act_con(ctx, *type_id, &cmd.payload)?;
        }
    }
    Ok(())
}

fn instant_control_act_con<S: AsduSender + ?Sized>(
    ctx: &mut CommandContext<'_, S>,
    type_id: u8,
    payload: &[u8],
) -> io::Result<()> {
    let cmd = ctx.cmd;
    let reply_ca = ctx.reply_ca;
    ctx.conn.send_asdu(&encode_command_act_con(
        type_id,
        reply_ca,
        cmd.ioa,
        COT_ACTIVATION_CON,
        payload,
    ))?;
    println!(
        "  -> {} ACT_CON (instant) CA={reply_ca} IOA={}",
        cmd.type_name(),
        cmd.ioa
    );
    Ok(())
}

fn clock_sync_time(cmd: &crate::cs104::asdu::ReceivedAsdu, time: [u8; 7]) -> [u8; 7] {
    if cmd.payload.len() >= 7 {
        time
    } else {
        encode_cp56time2a(Local::now())
    }
}

pub fn default_general_interrogation<S: AsduSender + ?Sized>(
    ctx: &mut CommandContext<'_, S>,
    qoi: u8,
) -> io::Result<()> {
    let cmd = ctx.cmd;
    let reply_ca = ctx.reply_ca;
    let expected = ctx.map.point_count();
    let sent = send_all_points(ctx.conn, ctx.license, ctx.state, ctx.map, COT_INTERROGATED)?;
    if sent != expected {
        return Err(io::Error::new(
            io::ErrorKind::Other,
            format!("GI: sent {sent}/{expected} interrogated ASDUs (check license / point map)"),
        ));
    }
    let act_term = encode_c_ic_na_1(reply_ca, cmd.ioa, COT_ACTIVATION_TERM, qoi);
    ctx.conn.send_asdu(&act_term)?;
    println!(
        "  -> C_IC_NA_1 ACT_TERM (GI complete: {sent} interrogated IOA(s), QOI={qoi})"
    );
    Ok(())
}

pub fn default_counter_interrogation<S: AsduSender + ?Sized>(
    ctx: &mut CommandContext<'_, S>,
    qoi: u8,
) -> io::Result<()> {
    let cmd = ctx.cmd;
    let reply_ca = ctx.reply_ca;

    if ctx.license.check_asdu_type(asdu::M_IT_NA_1).is_ok() {
        let body = encode_m_it_na_1(
            reply_ca,
            ctx.map.it_ioa,
            ctx.state.integrated_total,
            0,
            COT_COUNTER_INTERROGATED,
        );
        ctx.conn.send_asdu(&body)?;
        println!(
            "  -> M_IT_NA_1 IOA={} counter={}",
            ctx.map.it_ioa, ctx.state.integrated_total
        );
    }

    let act_term = encode_c_ci_na_1(reply_ca, cmd.ioa, COT_ACTIVATION_TERM, qoi);
    ctx.conn.send_asdu(&act_term)?;
    println!("  -> C_CI_NA_1 ACT_TERM");
    Ok(())
}

/// Optional follow-up after instant ACT_CON (e.g. apply received time to your RTU clock).
pub fn default_clock_sync<S: AsduSender + ?Sized>(
    ctx: &mut CommandContext<'_, S>,
    time: [u8; 7],
) -> io::Result<()> {
    let t = clock_sync_time(ctx.cmd, time);
    println!(
        "  clock sync payload IOA={} time=[{}]",
        ctx.cmd.ioa,
        t.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    );
    Ok(())
}

/// Control commands already received instant ACT_CON in [`send_instant_activation_confirm`].
pub fn default_command_activation_confirm<S: AsduSender + ?Sized>(
    _ctx: &mut CommandContext<'_, S>,
    _type_id: u8,
    _payload: &[u8],
) -> io::Result<()> {
    Ok(())
}
