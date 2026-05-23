//! Master command dispatch — implement [`MasterCommandHandler`] in your application.
//!
//! # Example
//!
//! ```ignore
//! use iec60870::cs104::{
//!     classify_master_command, CommandContext, DefaultCommandHandler,
//!     MasterCommand, MasterCommandHandler, ReceivedAsdu,
//! };
//!
//! struct AppHandler;
//!
//! impl MasterCommandHandler for AppHandler {
//!     fn on_clock_sync(
//!         &self,
//!         ctx: &mut CommandContext<'_>,
//!         cmd: &ReceivedAsdu,
//!         time: [u8; 7],
//!     ) -> std::io::Result<()> {
//!         println!("master requested clock sync");
//!         DefaultCommandHandler.on_clock_sync(ctx, cmd, time)
//!     }
//! }
//! ```

use std::io;

use crate::asdu::{
    C_CI_NA_1, C_CS_NA_1, C_DC_NA_1, C_IC_NA_1, C_RC_NA_1, C_SC_NA_1, C_SE_NA_1,
};
use crate::cs104::asdu::{reply_common_address, ReceivedAsdu, QOI_STATION};
use crate::cs104::commands::{
    default_clock_sync, default_command_activation_confirm, default_counter_interrogation,
    default_general_interrogation, send_instant_activation_confirm,
};
use crate::asdu_transport::AsduSender;
use crate::cs104::interactive::{DemoPointMap, OutstationState};
use crate::LicenseManager;

/// Parsed control-direction command from the master (after activation COT check).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MasterCommand {
    GeneralInterrogation {
        qoi: u8,
    },
    CounterInterrogation {
        qoi: u8,
    },
    ClockSync {
        time: [u8; 7],
    },
    SingleCommand {
        type_id: u8,
        payload: Vec<u8>,
    },
    DoubleCommand {
        type_id: u8,
        payload: Vec<u8>,
    },
    RegulatingStepCommand {
        payload: Vec<u8>,
    },
    SetpointCommand {
        type_id: u8,
        payload: Vec<u8>,
    },
    Unknown {
        type_id: u8,
    },
}

impl MasterCommand {
    pub fn type_id(&self) -> u8 {
        match self {
            Self::GeneralInterrogation { .. } => C_IC_NA_1,
            Self::CounterInterrogation { .. } => C_CI_NA_1,
            Self::ClockSync { .. } => C_CS_NA_1,
            Self::SingleCommand { type_id, .. }
            | Self::DoubleCommand { type_id, .. }
            | Self::SetpointCommand { type_id, .. } => *type_id,
            Self::RegulatingStepCommand { .. } => C_RC_NA_1,
            Self::Unknown { type_id } => *type_id,
        }
    }
}

/// Classify a received ASDU into a [`MasterCommand`] (activation COT only).
pub fn classify_master_command(cmd: &ReceivedAsdu) -> Option<MasterCommand> {
    if !cmd.is_control_command() || cmd.cot_cause() != 6 {
        return None;
    }
    Some(match cmd.type_id {
        C_IC_NA_1 => MasterCommand::GeneralInterrogation {
            qoi: cmd.payload.first().copied().unwrap_or(QOI_STATION),
        },
        C_CI_NA_1 => MasterCommand::CounterInterrogation {
            qoi: cmd.payload.first().copied().unwrap_or(5),
        },
        C_CS_NA_1 => {
            let mut time = [0u8; 7];
            if cmd.payload.len() >= 7 {
                time.copy_from_slice(&cmd.payload[0..7]);
            }
            MasterCommand::ClockSync { time }
        }
        C_SC_NA_1 => MasterCommand::SingleCommand {
            type_id: cmd.type_id,
            payload: cmd.payload.clone(),
        },
        C_DC_NA_1 => MasterCommand::DoubleCommand {
            type_id: cmd.type_id,
            payload: cmd.payload.clone(),
        },
        C_RC_NA_1 => MasterCommand::RegulatingStepCommand {
            payload: cmd.payload.clone(),
        },
        C_SE_NA_1 => MasterCommand::SetpointCommand {
            type_id: cmd.type_id,
            payload: cmd.payload.clone(),
        },
        other => MasterCommand::Unknown { type_id: other },
    })
}

/// Connection + outstation data needed to build protocol replies (CS104 or CS101 link).
pub struct CommandContext<'a, S: ?Sized> {
    pub conn: &'a mut S,
    pub license: &'a LicenseManager,
    pub state: &'a OutstationState,
    pub map: &'a DemoPointMap,
    /// Common address to use in replies (global CA 65535 is mapped to station CA).
    pub reply_ca: u16,
    pub cmd: &'a ReceivedAsdu,
}

impl<'a, S: ?Sized> CommandContext<'a, S> {
    pub fn new(
        conn: &'a mut S,
        license: &'a LicenseManager,
        state: &'a OutstationState,
        map: &'a DemoPointMap,
        cmd: &'a ReceivedAsdu,
    ) -> Self {
        let reply_ca = reply_common_address(cmd.common_address, map.common_address);
        Self {
            conn,
            license,
            state,
            map,
            reply_ca,
            cmd,
        }
    }
}

/// Application hook for each master command type.
///
/// Default implementations send standard IEC 60870-5-104 activation confirm / interrogation
/// sequences (same as [`DefaultCommandHandler`]).
pub trait MasterCommandHandler: Send + Sync {
    /// Called for every classified command before type-specific dispatch.
    fn on_command<S: AsduSender + ?Sized>(
        &self,
        _kind: &MasterCommand,
        _ctx: &mut CommandContext<'_, S>,
    ) -> io::Result<()> {
        Ok(())
    }

    fn on_general_interrogation<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        qoi: u8,
    ) -> io::Result<()> {
        default_general_interrogation(ctx, qoi)
    }

    fn on_counter_interrogation<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        qoi: u8,
    ) -> io::Result<()> {
        default_counter_interrogation(ctx, qoi)
    }

    fn on_clock_sync<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        time: [u8; 7],
    ) -> io::Result<()> {
        default_clock_sync(ctx, time)
    }

    fn on_single_command<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        payload: &[u8],
    ) -> io::Result<()> {
        default_command_activation_confirm(ctx, C_SC_NA_1, payload)
    }

    fn on_double_command<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        payload: &[u8],
    ) -> io::Result<()> {
        default_command_activation_confirm(ctx, C_DC_NA_1, payload)
    }

    fn on_regulating_step_command<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        payload: &[u8],
    ) -> io::Result<()> {
        default_command_activation_confirm(ctx, C_RC_NA_1, payload)
    }

    fn on_setpoint_command<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        type_id: u8,
        payload: &[u8],
    ) -> io::Result<()> {
        default_command_activation_confirm(ctx, type_id, payload)
    }

    fn on_unknown_command<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        type_id: u8,
    ) -> io::Result<()> {
        println!(
            "  (no handler for type {type_id} / {})",
            ctx.cmd.type_name()
        );
        Ok(())
    }
}

/// Standard demo replies (ACT_CON, interrogated data, ACT_TERM).
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultCommandHandler;

impl MasterCommandHandler for DefaultCommandHandler {}

/// Route one master command through [`MasterCommandHandler`].
pub fn dispatch_master_command<H: MasterCommandHandler, S: AsduSender + ?Sized>(
    handler: &H,
    ctx: &mut CommandContext<'_, S>,
) -> io::Result<()> {
    let Some(kind) = classify_master_command(ctx.cmd) else {
        if ctx.cmd.is_control_command() {
            println!(
                "  (ignored: COT {} is not activation)",
                ctx.cmd.cot_cause()
            );
        }
        return Ok(());
    };

    // ACT_CON goes out before interrogated data / ACT_TERM so the master sees an immediate reply.
    send_instant_activation_confirm(ctx, &kind)?;
    handler.on_command(&kind, ctx)?;

    match kind {
        MasterCommand::GeneralInterrogation { qoi } => handler.on_general_interrogation(ctx, qoi),
        MasterCommand::CounterInterrogation { qoi } => {
            handler.on_counter_interrogation(ctx, qoi)
        }
        MasterCommand::ClockSync { time } => handler.on_clock_sync(ctx, time),
        MasterCommand::SingleCommand { payload, .. } => {
            handler.on_single_command(ctx, &payload)
        }
        MasterCommand::DoubleCommand { payload, .. } => {
            handler.on_double_command(ctx, &payload)
        }
        MasterCommand::RegulatingStepCommand { payload } => {
            handler.on_regulating_step_command(ctx, &payload)
        }
        MasterCommand::SetpointCommand { type_id, payload } => {
            handler.on_setpoint_command(ctx, type_id, &payload)
        }
        MasterCommand::Unknown { type_id } => handler.on_unknown_command(ctx, type_id),
    }
}
