use anyhow::Result;

use crate::app::App;
use crate::cli::InitArgs;
use crate::workflows::initialize;

pub fn execute(app: &App, args: InitArgs) -> Result<()> {
    initialize::run(app, &args)
}
