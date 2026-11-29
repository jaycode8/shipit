use anyhow::Result;

use crate::app::App;
use crate::cli::PushArgs;
use crate::workflows::publish;

pub fn execute(app: &App, args: PushArgs) -> Result<()> {
    publish::run(app, &args)
}
