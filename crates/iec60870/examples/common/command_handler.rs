//! Shared [`MasterCommandHandler`] for outstation examples (extend or copy per project).

use std::io;

use iec60870::cs104::{
    default_clock_sync, default_counter_interrogation, default_general_interrogation,
    CommandContext, MasterCommand, MasterCommandHandler,
};
use iec60870::AsduSender;

pub struct AppCommandHandler;

impl MasterCommandHandler for AppCommandHandler {
    fn on_command<S: AsduSender + ?Sized>(
        &self,
        kind: &MasterCommand,
        ctx: &mut CommandContext<'_, S>,
    ) -> io::Result<()> {
        println!(
            "app handler: {kind:?} from master (CA={} IOA={})",
            ctx.cmd.common_address, ctx.cmd.ioa
        );
        Ok(())
    }

    fn on_general_interrogation<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        qoi: u8,
    ) -> io::Result<()> {
        println!("app: general interrogation QOI={qoi}");
        default_general_interrogation(ctx, qoi)
    }

    fn on_counter_interrogation<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        qoi: u8,
    ) -> io::Result<()> {
        println!("app: counter interrogation QOI={qoi}");
        default_counter_interrogation(ctx, qoi)
    }

    fn on_clock_sync<S: AsduSender + ?Sized>(
        &self,
        ctx: &mut CommandContext<'_, S>,
        time: [u8; 7],
    ) -> io::Result<()> {
        println!("app: clock synchronization");
        default_clock_sync(ctx, time)
    }
}
